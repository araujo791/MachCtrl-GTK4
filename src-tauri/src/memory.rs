// Port de _parse_dmidecode_blocks / get_memory_info (parte de slots)
// (backend/machctrl_server.py linhas 278-376)

use std::process::Command;

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct MemorySlot {
    pub empty: bool,
    pub locator: String,
    pub bank: String,
    pub size_gb: f64,
    pub mem_type: String,
    pub speed_mhz: i64,
    pub configured_speed_mhz: i64,
    pub voltage: f64,
    pub manufacturer: String,
    pub part_number: String,
    pub serial: String,
    pub rank: i64,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct MemorySlotsInfo {
    pub slots: Vec<MemorySlot>,
    pub total_slots: u32,
    pub occupied_slots: u32,
}

impl MemorySlotsInfo {
    fn empty_slot(&mut self, locator: &str) {
        let locator = match locator.trim() {
            "" | "NO DIMM" | "Unknown" | "Not Specified" | "Not Installed" => {
                format!("#{}", self.total_slots)
            }
            name => name.to_owned(),
        };
        self.slots.push(MemorySlot {
            locator,
            empty: true,
            ..Default::default()
        });
    }
}

/// Extrai o valor de um campo "Campo: valor" dentro de um bloco de texto do dmidecode.
/// `multiword` permite nomes de campo com espaço (ex: "Bank Locator").
fn field<'a>(block: &'a str, field_name: &str) -> Option<&'a str> {
    for line in block.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix(field_name) {
            if let Some(value) = rest.strip_prefix(':') {
                return Some(value.trim());
            }
        }
    }
    None
}

fn parse_size_to_gb(size_text: &str) -> Option<f64> {
    if size_text.contains("No Module") || size_text.contains("Not Installed") || size_text == "0" {
        return None;
    }
    let mut parts = size_text.split_whitespace();
    let val: f64 = parts.next()?.parse().ok()?;
    let unit = parts.next()?.to_lowercase();
    Some(match unit.as_str() {
        "kb" | "kib" => (val / (1024.0 * 1024.0) * 100.0).round() / 100.0,
        "mb" | "mib" => (val / 1024.0 * 10.0).round() / 10.0,
        "tb" | "tib" => val * 1024.0,
        _ => val, // gb, gib
    })
}

/// Equivalente a _parse_dmidecode_blocks(): separa a saída em blocos "Memory Device" e
/// extrai os campos relevantes de cada pente de RAM.
fn parse_dmidecode_blocks(output: &str) -> MemorySlotsInfo {
    let mut info = MemorySlotsInfo::default();

    // Divide a saída em blocos a cada ocorrência da linha "Memory Device"
    let blocks: Vec<&str> = output.split("Memory Device").skip(1).collect();

    for block in blocks {
        if !block.contains("Size:") {
            continue;
        }
        info.total_slots += 1;

        let Some(size_text) = field(block, "Size") else {
            continue;
        };
        if size_text.contains("No Module")
            || size_text.contains("Not Installed")
            || size_text.split_whitespace().next() == Some("0")
        {
            info.empty_slot(field(block, "Locator").unwrap_or(""));
            continue;
        }
        let size_gb = parse_size_to_gb(size_text).unwrap_or_default();
        info.occupied_slots += 1;

        let speed_mhz = field(block, "Speed")
            .and_then(|s| s.split_whitespace().next())
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let configured_speed_mhz = field(block, "Configured Memory Speed")
            .or_else(|| field(block, "Configured Clock Speed"))
            .and_then(|s| s.split_whitespace().next())
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        let voltage = field(block, "Configured Voltage")
            .or_else(|| field(block, "Minimum Voltage"))
            .and_then(|s| s.split_whitespace().next())
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(0.0);
        let mem_type = field(block, "Type")
            .unwrap_or("?")
            .split_whitespace()
            .next()
            .unwrap_or("?")
            .to_string();
        let locator = field(block, "Locator").unwrap_or("?").to_string();
        let bank = field(block, "Bank Locator").unwrap_or("").to_string();
        let mut manufacturer = field(block, "Manufacturer").unwrap_or("?").to_string();
        if matches!(
            manufacturer.as_str(),
            "Unknown" | "Not Specified" | "Undefined" | ""
        ) {
            manufacturer = "?".to_string();
        }
        let part_number = field(block, "Part Number").unwrap_or("?").to_string();
        let serial = field(block, "Serial Number").unwrap_or("").to_string();
        let rank = field(block, "Rank")
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);

        info.slots.push(MemorySlot {
            empty: false,
            locator,
            bank,
            size_gb,
            mem_type,
            speed_mhz,
            configured_speed_mhz,
            voltage,
            manufacturer,
            part_number,
            serial,
            rank,
        });
    }

    info
}

/// Dados SMBIOS publicados pelo systemd-udevd, acessíveis na sessão normal.
fn parse_udev(data: &str) -> MemorySlotsInfo {
    use std::collections::{BTreeMap, HashMap};
    let mut devices = BTreeMap::new();
    for line in data.lines() {
        let Some(rest) = line.strip_prefix("MEMORY_DEVICE_") else {
            continue;
        };
        let Some((index, property)) = rest.split_once('_') else {
            continue;
        };
        let Ok(index) = index.parse::<u32>() else {
            continue;
        };
        let Some((key, value)) = property.split_once('=') else {
            continue;
        };
        devices
            .entry(index)
            .or_insert_with(HashMap::new)
            .insert(key, value.trim());
    }
    let mut info = MemorySlotsInfo::default();
    for fields in devices.values() {
        let get = |key: &str| fields.get(key).copied().unwrap_or("");
        let bytes = get("SIZE").parse::<u64>().unwrap_or(0);
        info.total_slots += 1;
        if get("PRESENT") == "0" || (get("PRESENT") != "1" && bytes == 0 && get("TYPE").is_empty())
        {
            info.empty_slot(get("LOCATOR"));
            continue;
        }
        info.occupied_slots += 1;
        info.slots.push(MemorySlot {
            empty: false,
            locator: get("LOCATOR").into(),
            bank: get("BANK_LOCATOR").into(),
            size_gb: bytes as f64 / 1073741824.0,
            mem_type: get("TYPE").into(),
            speed_mhz: get("SPEED_MTS").parse().unwrap_or_default(),
            configured_speed_mhz: get("CONFIGURED_SPEED_MTS").parse().unwrap_or_default(),
            voltage: get("CONFIGURED_VOLTAGE").parse().unwrap_or_default(),
            manufacturer: get("MANUFACTURER").into(),
            part_number: get("PART_NUMBER").into(),
            serial: get("SERIAL_NUMBER").into(),
            rank: get("RANK").parse().unwrap_or_default(),
        });
    }
    info
}

#[test]
fn udev_counts_empty_slots_and_orders_modules() {
    let info = parse_udev("MEMORY_DEVICE_12_SIZE=8589934592\nMEMORY_DEVICE_1_PRESENT=0\nMEMORY_DEVICE_2_SIZE=17179869184\nMEMORY_DEVICE_2_LOCATOR=DIMM_C1\nMEMORY_DEVICE_2_SPEED_MTS=2133");
    assert_eq!((info.occupied_slots, info.total_slots), (2, 3));
    assert!(info.slots[0].empty);
    assert_eq!(info.slots[1].locator, "DIMM_C1");
    assert_eq!(info.slots[1].size_gb, 16.0);
    assert_eq!(info.slots[1].speed_mhz, 2133);
}

// A E5 D8 Max expõe 24 registros SMBIOS para oito conectores físicos.
// Não deduzir os slots de outras placas pela quantidade de RAM instalada.
fn adjust_layout(mut info: MemorySlotsInfo, vendor: &str, board: &str) -> MemorySlotsInfo {
    if vendor.trim().eq_ignore_ascii_case("Machinist")
        && board.trim().eq_ignore_ascii_case("E5 D8 Max")
        && info.total_slots > 8
        && info.occupied_slots <= 8
    {
        info.slots.retain(|slot| !slot.empty);
        info.total_slots = info.slots.len() as u32;
        while info.total_slots < 8 {
            info.total_slots += 1;
            info.empty_slot("");
        }
    }
    info
}

pub fn physical_slots(info: MemorySlotsInfo) -> MemorySlotsInfo {
    let vendor = std::fs::read_to_string("/sys/class/dmi/id/board_vendor").unwrap_or_default();
    let board = std::fs::read_to_string("/sys/class/dmi/id/board_name").unwrap_or_default();
    adjust_layout(info, &vendor, &board)
}

#[test]
fn d8_max_preserves_late_modules_and_other_boards() {
    let mut raw = MemorySlotsInfo::default();
    for i in 0..24 {
        raw.total_slots += 1;
        if i % 6 == 0 {
            raw.occupied_slots += 1;
            raw.slots.push(MemorySlot {
                locator: format!("DIMM_{i}"),
                ..Default::default()
            });
        } else {
            raw.empty_slot("");
        }
    }
    assert_eq!(
        adjust_layout(raw.clone(), "Other", "E5 D8 Max").total_slots,
        24
    );
    let fixed = adjust_layout(raw, "Machinist", "E5 D8 Max");
    assert_eq!((fixed.total_slots, fixed.occupied_slots), (8, 4));
    assert_eq!(fixed.slots[3].locator, "DIMM_18");
    assert_eq!(fixed.slots.iter().filter(|s| s.empty).count(), 4);
}

pub fn get_memory_slots() -> MemorySlotsInfo {
    physical_slots(read_slots())
}

fn read_slots() -> MemorySlotsInfo {
    if let Some(info) = read_smbios_from_sysfs() {
        if info.occupied_slots > 0 {
            return info;
        }
    }
    if let Ok(output) = Command::new("udevadm")
        .args(["info", "-q", "property", "/sys/class/dmi/id"])
        .output()
    {
        let info = parse_udev(&String::from_utf8_lossy(&output.stdout));
        if output.status.success() && info.occupied_slots > 0 {
            return info;
        }
    }
    Command::new("dmidecode")
        .args(["-t", "17"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| parse_dmidecode_blocks(&String::from_utf8_lossy(&out.stdout)))
        .unwrap_or_default()
}

/// Lê e parseia as tabelas SMBIOS diretamente de /sys/firmware/dmi/tables/DMI,
/// que o kernel expõe e normalmente é legível sem root (diferente do /dev/mem que
/// o dmidecode usa). Extrai as estruturas Type 17 (Memory Device).
fn read_smbios_from_sysfs() -> Option<MemorySlotsInfo> {
    let data = std::fs::read("/sys/firmware/dmi/tables/DMI").ok()?;
    let strings_intact = &data;
    let mut info = MemorySlotsInfo::default();
    let mut pos = 0usize;

    while pos + 4 <= strings_intact.len() {
        let struct_type = strings_intact[pos];
        let length = strings_intact[pos + 1] as usize;
        if length < 4 || pos + length > strings_intact.len() {
            break;
        }

        // Formatação: área formatada [pos..pos+length], depois strings terminadas
        // por \0\0. Precisamos localizar o fim do conjunto de strings.
        let formatted = &strings_intact[pos..pos + length];
        let mut str_end = pos + length;
        while str_end + 1 < strings_intact.len()
            && !(strings_intact[str_end] == 0 && strings_intact[str_end + 1] == 0)
        {
            str_end += 1;
        }
        // aponta pra depois do terminador duplo
        let strings_area = &strings_intact[pos + length..str_end.min(strings_intact.len())];

        if struct_type == 17 && length >= 0x12 {
            info.total_slots += 1;
            if let Some(slot) = parse_type17(formatted, strings_area) {
                info.occupied_slots += 1;
                info.slots.push(slot);
            } else {
                info.empty_slot(&smbios_string(strings_area, formatted[0x10]));
            }
        }

        // avança pro próximo (pula o \0\0 final)
        pos = str_end + 2;
        if struct_type == 127 {
            break; // End-of-table
        }
    }

    if info.total_slots > 0 {
        Some(info)
    } else {
        None
    }
}

/// Extrai a i-ésima string (1-indexed) da área de strings de uma estrutura SMBIOS.
fn smbios_string(strings_area: &[u8], index: u8) -> String {
    if index == 0 {
        return String::new();
    }
    strings_area
        .split(|&b| b == 0)
        .nth((index - 1) as usize)
        .map(|s| String::from_utf8_lossy(s).trim().to_string())
        .unwrap_or_default()
}

fn u16_at(data: &[u8], off: usize) -> u16 {
    if off + 1 < data.len() {
        u16::from_le_bytes([data[off], data[off + 1]])
    } else {
        0
    }
}

/// Parseia uma estrutura SMBIOS Type 17 (Memory Device). Offsets conforme a spec
/// DMTF SMBIOS. Retorna None se o slot estiver vazio (Size == 0).
fn parse_type17(fmt: &[u8], strings: &[u8]) -> Option<MemorySlot> {
    // Size está no offset 0x0C (2 bytes). 0 = slot vazio; 0xFFFF = desconhecido.
    let size_raw = u16_at(fmt, 0x0C);
    let locator = smbios_string(strings, *fmt.get(0x10).unwrap_or(&0));
    let bank = smbios_string(strings, *fmt.get(0x11).unwrap_or(&0));

    if size_raw == 0 {
        return None; // slot vazio
    }
    // Se bit 15 setado, valor em KB; senão em MB.
    let size_gb = if size_raw == 0xFFFF {
        0.0
    } else if size_raw == 0x7FFF {
        // Extended Size no offset 0x1C (4 bytes), em MB
        let ext = if fmt.len() >= 0x20 {
            u32::from_le_bytes([fmt[0x1C], fmt[0x1D], fmt[0x1E], fmt[0x1F]])
        } else {
            0
        };
        ext as f64 / 1024.0
    } else if size_raw & 0x8000 != 0 {
        (size_raw & 0x7FFF) as f64 / 1024.0 / 1024.0 // KB -> GB
    } else {
        size_raw as f64 / 1024.0 // MB -> GB
    };

    // Type no offset 0x12 (1 byte, enum)
    let mem_type = match fmt.get(0x12).copied().unwrap_or(0) {
        0x1A => "DDR4",
        0x1B => "LPDDR",
        0x1C => "LPDDR2",
        0x1D => "LPDDR3",
        0x1E => "LPDDR4",
        0x18 => "DDR3",
        0x22 => "DDR5",
        0x23 => "LPDDR5",
        _ => "?",
    }
    .to_string();

    // Speed no offset 0x15 (2 bytes, MT/s)
    let speed_mhz = u16_at(fmt, 0x15) as i64;
    // Configured Speed no offset 0x20 (2 bytes)
    let configured_speed_mhz = u16_at(fmt, 0x20) as i64;
    // Manufacturer (string idx no offset 0x17), Part Number (0x1A), Serial (0x18)
    let manufacturer = {
        let m = smbios_string(strings, *fmt.get(0x17).unwrap_or(&0));
        if m.is_empty() || matches!(m.as_str(), "Unknown" | "Not Specified" | "Undefined") {
            "?".to_string()
        } else {
            m
        }
    };
    let serial = smbios_string(strings, *fmt.get(0x18).unwrap_or(&0));
    let part_number = {
        let p = smbios_string(strings, *fmt.get(0x1A).unwrap_or(&0));
        if p.is_empty() {
            "?".to_string()
        } else {
            p
        }
    };
    // Configured Voltage no offset 0x26 (2 bytes, mV)
    let voltage = {
        let mv = u16_at(fmt, 0x26);
        if mv > 0 {
            mv as f64 / 1000.0
        } else {
            0.0
        }
    };

    Some(MemorySlot {
        empty: false,
        locator: if locator.is_empty() {
            "?".into()
        } else {
            locator
        },
        bank,
        size_gb,
        mem_type,
        speed_mhz,
        configured_speed_mhz,
        voltage,
        manufacturer,
        part_number,
        serial,
        rank: 0,
    })
}

#[test]
fn empty_slots_keep_positions() {
    let info = parse_dmidecode_blocks("Memory Device\n Size: No Module Installed\n Locator: B1\nMemory Device\n Size: 8 GB\n Locator: B2");
    assert_eq!((info.total_slots, info.occupied_slots), (2, 1));
    assert!(info.slots[0].empty);
    assert_eq!(info.slots[0].locator, "B1");
    assert!(!info.slots[1].empty);
}

#[test]
fn detected_slot_counts_agree() {
    let info = get_memory_slots();
    println!(
        "{} posições, {} ocupadas, {} vazias",
        info.total_slots,
        info.occupied_slots,
        info.slots.iter().filter(|s| s.empty).count()
    );
    assert_eq!(info.total_slots as usize, info.slots.len());
    assert_eq!(
        info.occupied_slots as usize,
        info.slots.iter().filter(|s| !s.empty).count()
    );
}
