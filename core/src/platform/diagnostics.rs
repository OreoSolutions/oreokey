//! Only aggregate edit metadata. Never log keycodes or typed text.
use std::{
    fs::{DirBuilder, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    sync::{
        mpsc::{sync_channel, SyncSender},
        OnceLock,
    },
};
const LIMIT: u64 = 1 << 20;

pub fn debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("OREOKEY_DEBUG").as_deref() == Ok("1"))
}

pub fn dlog(msg: &str) {
    if !debug_enabled() {
        return;
    }
    static TX: OnceLock<SyncSender<String>> = OnceLock::new();
    let tx = TX.get_or_init(|| {
        let (tx, rx) = sync_channel::<String>(128);
        let _ = std::thread::Builder::new()
            .name("oreokey-diagnostics".into())
            .spawn(move || -> io::Result<()> {
                let dir = crate::config::config_dir();
                DirBuilder::new().mode(0o700).recursive(true).create(&dir)?;
                let mut file = OpenOptions::new()
                    .append(true)
                    .create(true)
                    .mode(0o600)
                    .custom_flags(libc::O_NOFOLLOW)
                    .open(dir.join("debug.log"))?;
                file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
                let mut size = file.metadata()?.len();
                for line in rx {
                    append(&mut file, &mut size, &line)?;
                }
                Ok(())
            });
        tx
    });
    let _ = tx.try_send(msg.to_owned());
}

fn append(file: &mut File, size: &mut u64, msg: &str) -> io::Result<()> {
    let n = msg.len() as u64 + 1;
    if n > LIMIT {
        return Ok(());
    }
    if *size + n > LIMIT {
        file.set_len(0)?;
        *size = 0;
    }
    writeln!(file, "{msg}")?;
    *size += n;
    Ok(())
}

#[test]
fn truncates_during_session() {
    let path = std::env::temp_dir().join(format!("oreokey-log-{}", std::process::id()));
    let mut f = OpenOptions::new()
        .append(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    f.set_len(LIMIT).unwrap();
    let mut size = LIMIT;
    append(&mut f, &mut size, "done").unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "done\n");
    std::fs::remove_file(path).unwrap();
}
