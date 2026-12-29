// Serviço único para as curvas e as operações do MachCtrl que exigem escrita no sistema.
mod cleaner;
mod fancontrol;
mod gpu;
mod hwmon;
mod ipc;
mod memory;
mod procstat;
mod profiles;
mod tune;

use fancontrol::{FanControl, FanController, FanMode, SharedFanController};
use ipc::{Reply, Request, Response};
use std::{
    fs,
    os::fd::AsRawFd,
    os::unix::{
        fs::PermissionsExt,
        net::{UnixListener, UnixStream},
    },
    sync::{Arc, Mutex},
};

#[link(name = "systemd")]
extern "C" {
    fn sd_uid_is_on_seat(
        uid: libc::uid_t,
        require_active: libc::c_int,
        seat: *const libc::c_char,
    ) -> libc::c_int;
}

// O grupo wheel é verificado pelo kernel nas permissões do socket e do diretório.
fn active_peer(stream: &UnixStream) -> bool {
    let mut cred = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
    // SO_PEERCRED fornece a identidade do processo que abriu esta conexão.
    unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        ) == 0
            && (cred.uid == 0 || sd_uid_is_on_seat(cred.uid, 1, c"seat0".as_ptr()) > 0)
    }
}
fn resolve(
    id: &str,
    mode: FanMode,
    curve: Vec<fancontrol::CurvePoint>,
) -> Result<FanControl, String> {
    if mode == FanMode::Manual {
        return Err("Modo manual indisponível".into());
    }
    if mode == FanMode::Curve
        && (!(2..=32).contains(&curve.len())
            || curve
                .iter()
                .any(|p| !(0.0..=100.0).contains(&p.temp) || !(10.0..=100.0).contains(&p.pct))
            || curve.windows(2).any(|p| p[0].temp >= p[1].temp))
    {
        return Err("Curva inválida".into());
    }
    // Nunca use caminhos fornecidos pela interface ou índices hwmon de um boot anterior.
    let f = hwmon::read_all_temps_and_fans()
        .1
        .into_iter()
        .find(|f| {
            f.id == id && f.pwm_enable_path.is_some() && std::path::Path::new(&f.pwm_path).exists()
        })
        .ok_or("Ventoinha indisponível")?;
    let is_gpu = ["amdgpu", "nvidia", "radeon", "nouveau"]
        .iter()
        .any(|s| f.chip.to_lowercase().contains(s))
        || f.label.to_lowercase().contains("gpu");
    Ok(FanControl {
        pwm_path: f.pwm_path,
        pwm_enable_path: f.pwm_enable_path,
        chip: f.chip,
        is_gpu,
        mode,
        curve,
        manual_pct: 100,
    })
}
fn dispatch(req: Request, ctrl: &SharedFanController) -> Response {
    match req {
        Request::Memory => return Ok(Reply::Memory(memory::get_memory_slots())),
        Request::Fan(id, mode, curve) => {
            let fan = resolve(&id, mode, curve)?;
            let mut guard = ctrl.lock().map_err(|_| "Controle indisponível")?;
            let mut next = FanController {
                fans: guard.fans.clone(),
            };
            next.fans.insert(id, fan);
            fancontrol::save_config(&next)?;
            *guard = next;
        }
        Request::Profile(name) => {
            let info = profiles::get_profiles_info();
            if !info.available_profiles.contains(&name) {
                return Err("Perfil inválido".into());
            }
            profiles::apply_profile(&name, &info.available_governors, procstat::cpu_core_count())?;
        }
        Request::Congestion(a) => tune::set_congestion_control(&a)?,
        Request::Dirty(v) => tune::set_dirty_ratio(v)?,
        Request::Background(v) => tune::set_dirty_bg_ratio(v)?,
        Request::Swap(v) => tune::set_swappiness(v)?,
        Request::Pressure(v) => tune::set_cache_pressure(v)?,
        Request::Thp(m) => tune::set_thp(&m)?,
        Request::Scheduler(d, s) => {
            if !tune::get_io_schedulers()
                .iter()
                .any(|x| x.device == d && x.available.contains(&s))
            {
                return Err("Disco ou escalonador inválido".into());
            }
            tune::set_io_scheduler(&d, &s)?;
        }
        Request::Service(n, on) => {
            if !tune::SERVICES.contains(&n.as_str()) {
                return Err("Serviço inválido".into());
            }
            tune::set_service(&n, on)?;
        }
        Request::Clean(id) => {
            if !cleaner::get_available_clean_tasks()
                .iter()
                .any(|t| t.id == id && t.needs_root)
            {
                return Err("Tarefa inválida".into());
            }
            return Ok(Reply::Clean(cleaner::run_clean_task(&id)));
        }
    }
    Ok(Reply::Done)
}
fn main() -> std::io::Result<()> {
    let mut config = fancontrol::load_config();
    config.fans.retain(|id, fan| {
        if let Ok(current) = resolve(id, fan.mode.clone(), fan.curve.clone()) {
            *fan = current;
            true
        } else {
            false
        }
    });
    let ctrl = Arc::new(Mutex::new(config));
    fancontrol::spawn_control_thread(ctrl.clone());
    let _ = fs::remove_file(ipc::SOCKET);
    let listener = UnixListener::bind(ipc::SOCKET)?;
    fs::set_permissions(ipc::SOCKET, fs::Permissions::from_mode(0o660))?;
    for stream in listener.incoming() {
        let mut stream = stream?;
        let Ok(req) = ipc::receive(&mut stream, 16384, 2) else {
            continue;
        };
        let reply = if active_peer(&stream) {
            dispatch(req, &ctrl)
        } else {
            Err("Sessão local inativa".into())
        };
        let _ = ipc::send(&mut stream, &reply);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_untrusted_commands() {
        let ctrl = Arc::new(Mutex::new(FanController::default()));
        for req in [
            Request::Service("sshd".into(), true),
            Request::Clean("trash".into()),
            Request::Fan("amdgpu_fan1".into(), FanMode::Manual, vec![]),
            Request::Scheduler("../".into(), "bad".into()),
        ] {
            assert!(dispatch(req, &ctrl).is_err());
        }
    }
}
