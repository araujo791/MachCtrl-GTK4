// Port de get_available_clean_tasks / run_clean_task
// (backend/machctrl_server.py linhas 660-877)

use glob::glob;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Clone)]
pub struct CleanTask {
    pub id: String,
    pub label: String,
    pub description: String,
    pub needs_root: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct CleanResult {
    pub success: bool,
    pub result: String,
    pub cleaned: Option<String>,
    pub bytes: u64,
}

fn which(bin: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|dir| dir.join(bin).is_file()))
}

fn du(path: &str) -> u64 {
    Command::new("du")
        .args(["-sb", path])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .next()
                .and_then(|s| s.parse::<u64>().ok())
        })
        .unwrap_or(0)
}

fn fmt_size(b: u64) -> String {
    if b == 0 {
        return "0 B".to_string();
    }
    if b >= 1_073_741_824 {
        format!("{:.2} GB", b as f64 / 1_073_741_824.0)
    } else if b >= 1_048_576 {
        format!("{:.1} MB", b as f64 / 1_048_576.0)
    } else if b >= 1024 {
        format!("{:.0} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

/// Remove todos os arquivos que casam com os padrões glob informados, somando bytes liberados.
fn rm_glob(patterns: &[&str]) -> (u64, u32) {
    let mut freed = 0u64;
    let mut count = 0u32;
    for pattern in patterns {
        let Ok(paths) = glob(pattern) else { continue };
        for entry in paths.filter_map(|e| e.ok()) {
            let size = if entry.is_file() {
                fs::metadata(&entry).map(|m| m.len()).unwrap_or(0)
            } else {
                du(entry.to_string_lossy().as_ref())
            };
            let removed = if entry.is_dir() {
                fs::remove_dir_all(&entry).is_ok()
            } else {
                fs::remove_file(&entry).is_ok()
            };
            if removed {
                freed += size;
                count += 1;
            }
        }
    }
    (freed, count)
}

pub fn get_available_clean_tasks() -> Vec<CleanTask> {
    let mut tasks = vec![
        CleanTask { id: "pacman-cache".into(), label: "Cache do Pacman".into(), description: "Remove pacotes antigos (/var/cache/pacman/pkg)".into(), needs_root: true },
        CleanTask { id: "pacman-orphans".into(), label: "Pacotes Órfãos".into(), description: "Remove pacotes sem dependentes instalados".into(), needs_root: true },
        CleanTask { id: "journal-logs".into(), label: "Logs do Journal".into(), description: "Limpa logs do systemd (mantém últimos 7 dias)".into(), needs_root: true },
        CleanTask { id: "temp-files".into(), label: "Arquivos Temporários".into(), description: "Remove arquivos antigos de /tmp e /var/tmp".into(), needs_root: true },
        CleanTask { id: "thumb-cache".into(), label: "Cache de Miniaturas".into(), description: "Limpa thumbnails (~/.cache/thumbnails)".into(), needs_root: false },
        CleanTask { id: "coredumps".into(), label: "Core Dumps".into(), description: "Remove arquivos de crash do sistema".into(), needs_root: true },
    ];

    let trash_desc = "Esvazia a lixeira do usuário atual".to_string();
    tasks.push(CleanTask { id: "trash".into(), label: "Lixeira".into(), description: trash_desc, needs_root: false });

    let home = personal_home();

    if (which("pip3") || which("pip")) && Path::new(&format!("{home}/.cache/pip")).exists() {
        tasks.push(CleanTask { id: "pip-cache".into(), label: "Cache do Pip".into(), description: "Limpa cache Python (pip)".into(), needs_root: false });
    }
    if which("npm") && Path::new(&format!("{home}/.npm")).exists() {
        tasks.push(CleanTask { id: "npm-cache".into(), label: "Cache do npm".into(), description: "Limpa cache de pacotes Node.js (~/.npm)".into(), needs_root: false });
    }
    if which("yarn") && Path::new(&format!("{home}/.cache/yarn")).exists() {
        tasks.push(CleanTask { id: "yarn-cache".into(), label: "Cache do Yarn".into(), description: "Limpa cache do Yarn (~/.cache/yarn)".into(), needs_root: false });
    }
    if which("docker") && Path::new("/var/lib/docker").exists() {
        tasks.push(CleanTask { id: "docker-prune".into(), label: "Docker (imagens/containers)".into(), description: "Remove imagens e containers parados".into(), needs_root: true });
    }
    if which("flatpak") {
        tasks.push(CleanTask { id: "flatpak-unused".into(), label: "Flatpak não usados".into(), description: "Remove runtimes Flatpak desnecessários".into(), needs_root: false });
    }

    tasks.retain(|t| t.id != "pacman-cache" || which("paccache"));
    tasks
}

fn personal_home() -> String {
    std::env::var("SUDO_USER").ok()
        .and_then(|user| Command::new("/usr/bin/getent").args(["passwd", &user]).output().ok())
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|line| line.split(':').nth(5).map(str::to_owned))
        .unwrap_or_else(|| std::env::var("HOME").unwrap_or_default())
}

fn checked(cmd: &mut Command, msg: &str) -> CleanResult {
    let result = cmd.output();
    let success = matches!(&result, Ok(out) if out.status.success());
    let result = match result {
        Ok(_) if success => msg.to_owned(),
        Ok(out) => format!("Falha na limpeza. {}", String::from_utf8_lossy(&out.stderr).trim()),
        Err(e) => e.to_string(),
    };
    CleanResult { success, result, cleaned: None, bytes: 0 }
}

fn personal(args: &[&str], msg: &str) -> CleanResult {
    let mut cmd = if let Ok(user) = std::env::var("SUDO_USER") {
        let mut c = Command::new("/usr/bin/runuser");
        c.args(["-u", &user, "--", args[0]]);
        c
    } else { Command::new(args[0]) };
    checked(cmd.current_dir(personal_home()).args(&args[1..]), msg)
}

fn trash_command(kde: bool, gvfs: bool) -> Option<&'static [&'static str]> {
    if kde {
        Some(&["/usr/bin/ktrash6", "--empty"])
    } else if gvfs {
        Some(&["/usr/bin/gio", "trash", "--empty"])
    } else {
        None
    }
}

fn empty_trash() -> CleanResult {
    let kde = Path::new("/usr/bin/ktrash6").is_file();
    let gvfs = Path::new("/usr/lib/gvfsd-trash").is_file()
        || Path::new("/usr/libexec/gvfsd-trash").is_file();
    match trash_command(kde, gvfs) {
        Some(args) => personal(args, "Lixeira esvaziada"),
        None => CleanResult {
            success: false, result: "Instale o KIO do KDE ou GVfs para esvaziar a lixeira.".into(),
            cleaned: None, bytes: 0,
        },
    }
}

#[cfg(test)]
mod trash_tests {
    use super::trash_command;
    #[test]
    fn kde_first() {
        for gvfs in [true, false] {
            assert_eq!(trash_command(true, gvfs).unwrap(), ["/usr/bin/ktrash6", "--empty"]);
        }
    }
    #[test]
    fn gvfs_only() {
        assert_eq!(trash_command(false, true).unwrap(), ["/usr/bin/gio", "trash", "--empty"]);
    }
    #[test]
    fn missing_backend() {
        assert!(trash_command(false, false).is_none());
    }
}

pub fn run_clean_task(task_id: &str) -> CleanResult {
    match task_id {
        "pacman-cache" => {
            let before = du("/var/cache/pacman/pkg");
            let status = checked(Command::new("paccache").args(["-rk1"]), "OK");
            if !status.success { return status; }
            let status = checked(Command::new("paccache").args(["-ruk0"]), "OK");
            if !status.success { return status; }
            let freed = before.saturating_sub(du("/var/cache/pacman/pkg"));
            CleanResult { success: true, result: "Cache limpo (1 versão mantida)".into(), cleaned: Some(fmt_size(freed)), bytes: freed }
        }
        "pacman-orphans" => {
            let r = Command::new("pacman").args(["-Qdtq"]).output();
            let orphans: Vec<String> = r
                .map(|o| String::from_utf8_lossy(&o.stdout).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
                .unwrap_or_default();
            if orphans.is_empty() {
                return CleanResult { success: true, result: "Nenhum órfão encontrado".into(), cleaned: None, bytes: 0 };
            }
            let mut args = vec!["-Rns".to_string(), "--noconfirm".to_string()];
            args.extend(orphans.clone());
            let status = checked(Command::new("pacman").args(&args), "OK");
            if !status.success { return status; }
            CleanResult { success: true, result: format!("{} pacote(s) removido(s)", orphans.len()), cleaned: Some(format!("{} pacotes", orphans.len())), bytes: 0 }
        }
        "journal-logs" => {
            let before = du("/var/log/journal");
            let status = checked(Command::new("journalctl").args(["--vacuum-time=7d"]), "OK");
            if !status.success { return status; }
            let freed = before.saturating_sub(du("/var/log/journal"));
            CleanResult { success: true, result: "Logs compactados (7 dias mantidos)".into(), cleaned: Some(fmt_size(freed)), bytes: freed }
        }
        "temp-files" => checked(Command::new("/usr/bin/systemd-tmpfiles")
            .args(["--clean", "--prefix=/tmp", "--prefix=/var/tmp"]), "Limpeza conforme as regras do sistema concluída"),
        "thumb-cache" => personal(&["/usr/bin/rm", "-rf", "--", ".cache/thumbnails"], "Miniaturas removidas"),
        "coredumps" => {
            let (freed, count) = rm_glob(&["/var/lib/systemd/coredump/*"]);
            CleanResult { success: true, result: format!("{count} core dump(s) removido(s)"), cleaned: Some(fmt_size(freed)), bytes: freed }
        }
        "trash" => empty_trash(),
        "pip-cache" => personal(&[if which("pip3") { "pip3" } else { "pip" }, "cache", "purge"], "Cache pip limpo"),
        "npm-cache" => personal(&["npm", "cache", "clean", "--force"], "Cache npm limpo"),
        "yarn-cache" => personal(&["yarn", "cache", "clean"], "Cache yarn limpo"),
        "docker-prune" => {
            let r = Command::new("docker").args(["system", "prune", "-f"]).output();
            let freed = r
                .map(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .find(|l| l.to_lowercase().contains("reclaimed"))
                        .and_then(parse_docker_size)
                        .unwrap_or(0)
                })
                .unwrap_or(0);
            CleanResult { success: true, result: "Docker limpo".into(), cleaned: Some(if freed > 0 { fmt_size(freed) } else { "feito".into() }), bytes: freed }
        }
        "flatpak-unused" => {
            let r = Command::new("flatpak").args(["uninstall", "--user", "--unused", "-y"]).output();
            let removed = r
                .map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.contains("Removing")).count())
                .unwrap_or(0);
            CleanResult {
                success: true,
                result: if removed > 0 { format!("{removed} runtime(s) removido(s)") } else { "Nenhum runtime desnecessário".into() },
                cleaned: if removed > 0 { Some(format!("{removed} pacotes")) } else { None },
                bytes: 0,
            }
        }
        other => CleanResult { success: false, result: format!("Tarefa desconhecida: {other}"), cleaned: Some("—".into()), bytes: 0 },
    }
}

/// Extrai algo como "1.2GB" da saída do `docker system prune` e converte pra bytes.
/// Parsing manual sem a crate `regex`: procura número seguido de unidade (B, kB, MB, GB).
fn parse_docker_size(line: &str) -> Option<u64> {
    let units = [("GB", 1_073_741_824f64), ("MB", 1_048_576f64), ("kB", 1024f64), ("B", 1f64)];
    for (unit, mult) in units {
        if let Some(pos) = line.find(unit) {
            let prefix = &line[..pos];
            let num: String = prefix.chars().rev().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            let num: String = num.chars().rev().collect();
            if let Ok(v) = num.parse::<f64>() {
                return Some((v * mult) as u64);
            }
        }
    }
    None
}
