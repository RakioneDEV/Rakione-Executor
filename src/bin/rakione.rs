// SPDX-License-Identifier: AGPL-3.0-or-later
use ring::signature::{ED25519, UnparsedPublicKey};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{IsTerminal, Read, Seek, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

const RELEASES: &str = "https://rakione.ryvione.dev/download";
const RELEASE_KEY: &str = include_str!("release.pub");

const MAX_ARCHIVE: u64 = 2 << 30;
const PROGRAMS: [&str; 4] = ["rakione", "ui", "librakione.so", "nightcap/mocktail"];
const ICONS: [(&str, &[u8]); 2] = [
    ("256x256/apps/rakione.png", include_bytes!("../../assets/logo-icon.png")),
    ("scalable/apps/rakione.svg", include_bytes!("../../assets/logo.svg")),
];
const HELP: &str = "Usage: rakione COMMAND

  setup      install Rakione for this user
  update     install the newest version
  uninstall  remove Rakione; asks before touching your scripts and settings
  version    show the installed version";

const WARNING: &str = "\
Warning: Rakione is currently detected, I don't know what's causing it yet so
I HEAVILY recommend using an Alt account when playing Roblox with Rakione.";

type Result<T> = std::result::Result<T, String>;

trait Context<T> {
    fn context(self, what: impl std::fmt::Display) -> Result<T>;
}

impl<T, E: std::fmt::Display> Context<T> for std::result::Result<T, E> {
    fn context(self, what: impl std::fmt::Display) -> Result<T> {
        self.map_err(|e| format!("{what}: {e}"))
    }
}

struct Places {
    home: PathBuf,
    share: PathBuf,
    config: PathBuf,
}

impl Places {
    fn from_env() -> Result<Self> {
        let dir = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = dir("HOME").ok_or("HOME is not set")?;
        Ok(Self {
            share: dir("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share")),
            config: dir("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
            home,
        })
    }

    fn root(&self) -> PathBuf {
        self.share.join("Rakione")
    }

    fn versions(&self) -> PathBuf {
        self.root().join("versions")
    }

    fn current(&self) -> PathBuf {
        self.root().join("current")
    }

    fn command(&self) -> PathBuf {
        self.home.join(".local/bin/rakione")
    }

    fn desktop_entry(&self) -> PathBuf {
        self.share.join("applications/rakione.desktop")
    }

    fn icon(&self, name: &str) -> PathBuf {
        self.share.join("icons/hicolor").join(name)
    }

    fn installed(&self) -> Option<PathBuf> {
        self.current().canonicalize().ok()
    }

    fn personal(&self) -> Vec<PathBuf> {
        [self.config.join("rakione"), self.home.join(".rakione"), self.root().join("logs")]
            .into_iter()
            .filter(|p| p.exists())
            .collect()
    }

    fn lock(&self) -> Result<File> {
        fs::create_dir_all(self.root()).context("cannot create the Rakione folder")?;
        let file = File::create(self.root().join(".lock")).context("cannot create the lock file")?;
        file.try_lock().map_err(|_| "another setup, update or uninstall is running")?;
        Ok(file)
    }
}

fn parse_version(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn folder_version(folder: &Path) -> Option<&str> {
    Some(folder.file_name()?.to_str()?.split_once('-')?.0)
}

struct Release {
    version: String,
    file: String,
    size: u64,
    sha256: String,
}

impl Release {
    fn verify(signed: &[u8], key: &[u8]) -> Result<Self> {
        let (signature, json) = signed.split_at_checked(64).ok_or("release.bin is not valid")?;
        UnparsedPublicKey::new(&ED25519, key)
            .verify(json, signature)
            .map_err(|_| "the release is not signed by Rakione's key; nothing was installed")?;
        let json: serde_json::Value = serde_json::from_slice(json).context("release.bin")?;
        let text = |name: &str| json[name].as_str().map(str::to_string).ok_or(format!("release.bin has no {name}"));
        let release = Self {
            version: text("version")?,
            file: text("file")?,
            size: json["size"].as_u64().ok_or("release.bin has no size")?,
            sha256: text("sha256")?,
        };
        let plain = |s: &str| !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        if parse_version(&release.version).is_none()
            || !plain(&release.file)
            || release.size > MAX_ARCHIVE
            || release.sha256.len() != 64
            || !plain(&release.sha256)
        {
            return Err("release.bin is not valid".into());
        }
        Ok(release)
    }

    fn folder(&self) -> String {
        format!("{}-{}", self.version, &self.sha256[..12])
    }
}

fn get(url: &str) -> Result<Box<dyn Read + Send + Sync>> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(60))
        .user_agent(concat!("Rakione/", env!("CARGO_PKG_VERSION")))
        .build();
    Ok(agent.get(url).call().context("download failed")?.into_reader())
}

fn get_small(url: &str) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    get(url)?.take(64 * 1024).read_to_end(&mut bytes).context("download failed")?;
    Ok(bytes)
}

fn download(url: &str, release: &Release, to: &Path) -> Result<File> {
    let mut file = File::options().read(true).write(true).create_new(true).open(to).context("cannot save the download")?;
    let mut from = get(url)?.take(release.size + 1);
    let (mut hash, mut done, mut shown) = (Sha256::new(), 0u64, u64::MAX);
    let live = std::io::stderr().is_terminal();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        let n = from.read(&mut buffer).context("download failed")?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        file.write_all(&buffer[..n]).context("cannot save the download")?;
        done += n as u64;
        let percent = done * 100 / release.size.max(1);
        if percent != shown && live {
            shown = percent;
            eprint!("\rDownloading {} {:.0} MB", bar(percent), release.size as f64 / 1e6);
        }
    }
    if shown != u64::MAX {
        eprintln!();
    }
    let sha256: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != release.size || !sha256.eq_ignore_ascii_case(&release.sha256) {
        return Err("the download is damaged or incomplete; nothing was changed. Try again".into());
    }
    if live {
        eprintln!("SHA-256 {sha256} OK (matches the signed release)");
    }
    file.rewind().context("cannot read the download")?;
    Ok(file)
}

fn bar(percent: u64) -> String {
    let filled = percent.min(100) as usize * 30 / 100;
    format!("[{}{}]", "#".repeat(filled), "-".repeat(30 - filled))
}

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fetch(places: &Places, url: &str, release: &Release) -> Result<PathBuf> {
    let folder = places.versions().join(release.folder());
    if folder.exists() {
        return Ok(folder);
    }
    fs::create_dir_all(places.versions()).context("cannot create the versions folder")?;
    let scratch = |name: &str| {
        let path = Scratch(places.versions().join(name));
        let _ = fs::remove_file(&path.0);
        let _ = fs::remove_dir_all(&path.0);
        path
    };
    let (archive, unpacked) = (scratch(".download"), scratch(".unpacked"));
    let file = download(&format!("{url}/{}", release.file), release, &archive.0)?;
    fs::create_dir(&unpacked.0).context("cannot unpack")?;
    if std::io::stderr().is_terminal() {
        eprintln!("Unpacking, this takes a moment...");
    }
    tar::Archive::new(flate2::read::GzDecoder::new(std::io::BufReader::new(file))).unpack(&unpacked.0).context("cannot unpack")?;
    if let Some(missing) = PROGRAMS.iter().find(|p| !unpacked.0.join(p).exists()) {
        return Err(format!("the release has no {missing}; nothing was changed"));
    }
    let dir = File::open(&unpacked.0).context("cannot unpack")?;
    if unsafe { libc::syncfs(dir.as_raw_fd()) } != 0 {
        return Err(format!("cannot save the release: {}", std::io::Error::last_os_error()));
    }
    fs::rename(&unpacked.0, &folder).context("cannot install the release")?;
    Ok(folder)
}

fn point(link: &Path, target: &Path) -> Result<()> {
    let new = Scratch(link.with_extension("new"));
    let _ = fs::remove_file(&new.0);
    symlink(target, &new.0).and_then(|()| fs::rename(&new.0, link)).context(format!("cannot create {}", link.display()))
}

fn write(path: &Path, content: &[u8]) -> Result<()> {
    let write = || {
        fs::create_dir_all(path.parent().unwrap_or(path))?;
        fs::write(path, content)
    };
    write().context(format!("cannot write {}", path.display()))
}

fn exec(program: &Path) -> String {
    let mut quoted = String::from("\"");
    for c in program.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' => quoted.extend(['\\', '\\', c]),
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted + "\""
}

fn add_launchers(places: &Places) -> Result<()> {
    for (name, image) in ICONS {
        write(&places.icon(name), image)?;
    }
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=Rakione\nComment=Run Luau scripts in Roblox\nExec={}\nIcon=rakione\n\
         Terminal=false\nCategories=Game;Development;\nStartupWMClass=rakione\n",
        exec(&places.current().join("ui"))
    );
    write(&places.desktop_entry(), entry.as_bytes())
}

fn is_ours(command: &Path, places: &Places) -> bool {
    fs::read_link(command).is_ok_and(|to| to.starts_with(places.root()))
}

fn in_use(folder: &Path) -> bool {
    in_use_by_others(Path::new("/proc"), std::process::id(), folder)
}

fn in_use_by_others(proc: &Path, own: u32, folder: &Path) -> bool {
    let Ok(processes) = fs::read_dir(proc) else { return false };
    processes.flatten().any(|p| {
        p.file_name().to_str().and_then(|n| n.parse::<u32>().ok()).is_some_and(|pid| pid != own)
            && fs::read_link(p.path().join("exe")).is_ok_and(|exe| exe.starts_with(folder))
    })
}

fn install(places: &Places, url: &str, key: &[u8], update: bool) -> Result<String> {
    let _lock = places.lock()?;
    let old = places.installed();
    if update && old.is_none() {
        return Err("Rakione is not installed. Run: rakione setup".into());
    }
    let command = places.command();
    if command.symlink_metadata().is_ok() && !is_ours(&command, places) {
        return Err(format!("{} exists and is not from Rakione. Move it away first", command.display()));
    }

    let release = Release::verify(&get_small(&format!("{url}/release.bin"))?, key)?;
    let had = old.as_deref().and_then(folder_version).and_then(parse_version);
    if had > parse_version(&release.version) {
        return Err(format!("the server offers {}, which is older than what is installed", release.version));
    }
    if update && old.as_deref().and_then(Path::file_name) == Some(release.folder().as_ref()) {
        return Ok(format!("Rakione {} is installed and up to date.", release.version));
    }
    let new = fetch(places, url, &release)?.canonicalize().context("cannot install the release")?;

    fs::create_dir_all(command.parent().unwrap_or(&command)).context("cannot create ~/.local/bin")?;
    add_launchers(places)?;
    point(&command, &places.current().join("rakione"))?;
    point(&places.current(), &new)?;

    let versions = places.versions().canonicalize().unwrap_or(places.versions());
    for other in fs::read_dir(versions).into_iter().flatten().flatten().map(|e| e.path()) {
        if other != new && Some(&other) != old.as_ref() && !in_use(&other) {
            let _ = fs::remove_dir_all(other);
        }
    }
    Ok(match old {
        Some(old) if old == new => format!("Rakione {} is installed and up to date.", release.version),
        Some(_) => format!("Rakione is now {}. Restart it if it is open.", release.version),
        None => format!("Rakione {} is installed. Open it from your app launcher.", release.version),
    })
}

fn uninstall(places: &Places, confirm: impl FnOnce(&[PathBuf]) -> bool) -> Result<String> {
    let lock = places.lock()?;
    if in_use(&places.versions().canonicalize().unwrap_or(places.versions())) {
        return Err("Rakione or its Nightcap is running. Close it first".into());
    }
    let remove = |path: &Path| match fs::symlink_metadata(path) {
        Err(_) => Ok(()),
        Ok(m) if m.is_dir() => fs::remove_dir_all(path),
        Ok(_) => fs::remove_file(path),
    };
    let mut paths: Vec<PathBuf> = ICONS.iter().map(|(name, _)| places.icon(name)).collect();
    paths.push(places.desktop_entry());
    if is_ours(&places.command(), places) {
        paths.push(places.command());
    }
    paths.extend([places.current(), places.versions()]);
    for path in paths {
        remove(&path).context(format!("cannot remove {}", path.display()))?;
    }
    let personal = places.personal();
    let mut message = "Rakione is uninstalled. Nightcap's own files and Roblox were not touched.".to_string();
    if !personal.is_empty() {
        if confirm(&personal) {
            for path in &personal {
                remove(path).context(format!("cannot remove {}", path.display()))?;
            }
        } else {
            message += "\nYour files are still in:";
            personal.iter().for_each(|p| message += &format!("\n  {}", p.display()));
        }
    }
    let _ = fs::remove_file(places.root().join(".lock"));
    drop(lock);
    let _ = fs::remove_dir(places.root());
    Ok(message)
}

struct Sandbox {
    file: PathBuf,
    rule: String,
}

impl Sandbox {
    fn needed(places: &Places) -> Option<Self> {
        Path::new("/proc/sys/kernel/apparmor_restrict_unprivileged_userns").exists().then(|| Self::new(places))?
    }

    fn new(places: &Places) -> Option<Self> {
        let versions = places.versions().canonicalize().ok()?;
        let versions = versions.to_str()?;
        if !versions.bytes().all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b)) {
            return None;
        }
        let name = format!("rakione-{}", unsafe { libc::geteuid() });
        let rule = format!(
            "abi <abi/4.0>,\nprofile {name} {versions}/*/nightcap/bin/mocktail_webview_helper flags=(unconfined) {{\n  userns,\n}}\n"
        );
        Some(Self { file: Path::new("/etc/apparmor.d").join(name), rule })
    }

    fn allow(&self) -> bool {
        if fs::read_to_string(&self.file).is_ok_and(|now| now == self.rule) {
            return true;
        }
        println!(
            "Rakione is installed. One last step: Ubuntu blocks the window that shows Roblox profiles\n\
             and the server list. Your password adds a rule that allows it. Ctrl+C skips this."
        );
        self.sudo("printf %s \"$2\" > \"$1\" && apparmor_parser -r \"$1\" || { rm -f \"$1\"; exit 1; }")
    }

    fn remove(&self) -> bool {
        if !self.file.exists() {
            return true;
        }
        println!("Your password removes the rule that setup added to Ubuntu.");
        self.sudo("apparmor_parser -R \"$1\"; rm -f \"$1\"")
    }

    fn sudo(&self, script: &str) -> bool {
        let mut command = std::process::Command::new("sudo");
        command.args(["sh", "-c", script, "sh"]).arg(&self.file).arg(&self.rule);
        command.status().is_ok_and(|status| status.success())
    }
}

fn ask_to_delete(personal: &[PathBuf]) -> bool {
    if !std::io::stdin().is_terminal() {
        return false;
    }
    println!("Your scripts, workspace, settings and logs are in:");
    personal.iter().for_each(|p| println!("  {}", p.display()));
    print!("Type \"delete\" to delete them too, or press Enter to keep them: ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok() && answer.trim() == "delete"
}

fn accept_warning() -> Result<()> {
    let mut terminal = File::options().read(true).write(true).open("/dev/tty").map_err(|_| "run this in a terminal")?;
    write!(terminal, "{WARNING}\n\nType \"yes\" to install Rakione: ").context("cannot ask")?;
    let mut answer = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(terminal), &mut answer).context("cannot ask")?;
    if answer.trim().eq_ignore_ascii_case("yes") { Ok(()) } else { Err("nothing was installed".into()) }
}

fn decode_key(hex: &str) -> Option<Vec<u8>> {
    let hex = hex.trim();
    (hex.len() == 64 && hex.is_ascii())
        .then(|| (0..64).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect())?
}

fn run(command: &str) -> Result<String> {
    if unsafe { libc::geteuid() } == 0 {
        return Err("run this as your normal user, without sudo".into());
    }
    let places = Places::from_env()?;
    match command {
        "setup" | "update" => {
            let key = decode_key(RELEASE_KEY).ok_or("this build has no release key, so it cannot install anything")?;
            if places.installed().is_none() && command == "setup" {
                accept_warning()?;
            }
            let mut message = install(&places, RELEASES, &key, command == "update")?;
            if command == "setup" && Sandbox::needed(&places).is_some_and(|s| !s.allow()) {
                message += "\nRoblox profiles and the server list will not open. To fix that, run: rakione setup";
            }
            Ok(message)
        }
        "uninstall" => {
            let sandbox = Sandbox::needed(&places);
            let mut message = uninstall(&places, ask_to_delete)?;
            if let Some(sandbox) = sandbox.filter(|s| !s.remove()) {
                message += &format!("\nOne rule is left. To remove it, run: sudo rm {}", sandbox.file.display());
            }
            Ok(message)
        }
        "version" => match places.installed().as_deref().and_then(folder_version) {
            Some(version) => Ok(format!("Rakione {version}")),
            None => Err("Rakione is not installed".into()),
        },
        _ => Err(HELP.into()),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [help] if help == "--help" || help == "-h" || help == "help" => println!("{HELP}"),
        [command] => match run(command) {
            Ok(message) => println!("{message}"),
            Err(e) => {
                eprintln!("rakione: {e}");
                std::process::exit(1);
            }
        },
        _ => {
            eprintln!("{HELP}");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn signed(key: &Ed25519KeyPair, json: &str) -> Vec<u8> {
        [key.sign(json.as_bytes()).as_ref(), json.as_bytes()].concat()
    }

    static SERIAL: Mutex<()> = Mutex::new(());

    struct World {
        places: Places,
        url: String,
        files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
        key: Ed25519KeyPair,
        _home: Scratch,
        _serial: std::sync::MutexGuard<'static, ()>,
    }

    impl World {
        fn new(name: &str) -> Self {
            let serial = SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let home = std::env::temp_dir().join(format!("rakione-setup-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&home);
            fs::create_dir_all(&home).unwrap();
            let home = home.canonicalize().unwrap();
            let files: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let served = Arc::clone(&files);
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let mut lines = BufReader::new(&stream).lines().map_while(std::result::Result::ok);
                    let path = lines.next().unwrap_or_default().split(' ').nth(1).unwrap_or("/").trim_start_matches('/').to_string();
                    lines.find(|l| l.is_empty());
                    let body = served.lock().unwrap().get(&path).cloned();
                    let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
                    let body = body.unwrap_or_default();
                    let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                    let _ = (&stream).write_all(&[head.as_bytes(), &body].concat());
                }
            });
            Self {
                places: Places { share: home.join("share"), config: home.join("config"), home: home.clone() },
                url,
                files,
                key: Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap(),
                _home: Scratch(home),
                _serial: serial,
            }
        }

        fn publish(&self, version: &str, programs: &[&str]) {
            let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
            for name in programs {
                let mut header = tar::Header::new_gnu();
                header.set_size(version.len() as u64);
                header.set_mode(0o755);
                tar.append_data(&mut header, name, version.as_bytes()).unwrap();
            }
            let archive = tar.into_inner().unwrap().finish().unwrap();
            let sha256: String = Sha256::digest(&archive).iter().map(|b| format!("{b:02x}")).collect();
            let json = format!(r#"{{"version":"{version}","file":"r.tar.gz","size":{},"sha256":"{sha256}"}}"#, archive.len());
            let mut files = self.files.lock().unwrap();
            files.insert("release.bin".into(), signed(&self.key, &json));
            files.insert("r.tar.gz".into(), archive);
        }

        fn install(&self, update: bool) -> Result<String> {
            install(&self.places, &self.url, self.key.public_key().as_ref(), update)
        }

        fn active(&self) -> Option<String> {
            fs::read_to_string(self.places.current().join("ui")).ok()
        }

        fn leftovers(&self) -> usize {
            fs::read_dir(self.places.versions()).map_or(0, |d| d.flatten().filter(|e| e.file_name().to_string_lossy().starts_with('.')).count())
        }
    }

    #[test]
    fn setup_update_uninstall() {
        let w = World::new("cycle");
        assert!(w.install(true).unwrap_err().contains("not installed"));
        w.publish("0.9.0", &PROGRAMS);
        w.install(false).unwrap();
        assert_eq!(w.active().as_deref(), Some("0.9.0"));
        assert_eq!(fs::read_to_string(w.places.command()).unwrap(), "0.9.0");
        assert!(fs::read_to_string(w.places.desktop_entry()).unwrap().contains("Rakione/current/ui\"\n"));
        assert!(w.install(true).unwrap().contains("up to date"));

        for version in ["0.9.1", "0.10.0"] {
            w.publish(version, &PROGRAMS);
            w.install(true).unwrap();
            assert_eq!(w.active().as_deref(), Some(version));
        }
        assert_eq!(fs::read_dir(w.places.versions()).unwrap().count(), 2);

        let settings = w.places.config.join("rakione/settings.conf");
        write(&settings, b"mine").unwrap();
        let message = uninstall(&w.places, |_| false).unwrap();
        assert!(message.contains("config/rakione"), "{message}");
        assert!(settings.exists());
        for gone in [w.places.root(), w.places.command(), w.places.desktop_entry(), w.places.icon(ICONS[0].0)] {
            assert!(gone.symlink_metadata().is_err(), "{}", gone.display());
        }
        uninstall(&w.places, |_| true).unwrap();
        assert!(!settings.exists());
    }

    #[test]
    #[ignore = "needs Ubuntu and sudo without a password"]
    fn ubuntu_allows_the_browser_sandbox() {
        let w = World::new("sandbox");
        let bin = w.places.versions().join("1/nightcap/bin");
        fs::create_dir_all(&bin).unwrap();
        let (helper, child) = (bin.join("mocktail_webview_helper"), w.places.home.join("child"));
        fs::copy("/usr/bin/env", &helper).unwrap();
        fs::copy("/usr/bin/unshare", &child).unwrap();
        let works = || std::process::Command::new(&helper).arg(&child).args(["-Ur", "true"]).status().unwrap().success();
        let sandbox = Sandbox::needed(&w.places).unwrap();
        assert!(!works());
        assert!(sandbox.allow() && works() && sandbox.allow());
        assert!(sandbox.remove() && !sandbox.file.exists() && !works());
    }

    #[test]
    fn a_strange_folder_name_never_reaches_the_rule() {
        let mut w = World::new("strange");
        fs::create_dir_all(w.places.versions()).unwrap();
        assert!(Sandbox::new(&w.places).unwrap().rule.contains("/*/nightcap/bin/mocktail_webview_helper flags"));
        w.places.share = w.places.home.join("a {b}");
        fs::create_dir_all(w.places.versions()).unwrap();
        assert!(Sandbox::new(&w.places).is_none());
    }

    #[test]
    fn does_not_count_itself_as_running() {
        let w = World::new("proc");
        let (proc, folder) = (w.places.home.join("proc"), w.places.home.join("folder"));
        fs::create_dir_all(proc.join("7")).unwrap();
        fs::create_dir_all(proc.join("8")).unwrap();
        fs::create_dir_all(&folder).unwrap();
        symlink(folder.join("ui"), proc.join("7/exe")).unwrap();
        assert!(!in_use_by_others(&proc, 7, &folder));
        symlink(folder.join("ui"), proc.join("8/exe")).unwrap();
        assert!(in_use_by_others(&proc, 7, &folder));
    }

    #[test]
    fn a_running_version_is_kept() {
        let w = World::new("running");
        fs::create_dir(w.places.home.join("real")).unwrap();
        symlink("real", &w.places.share).unwrap();
        w.publish("0.9.0", &PROGRAMS);
        w.install(false).unwrap();
        let old = w.places.installed().unwrap();
        fs::copy("/bin/sleep", old.join("ui")).unwrap();
        let mut window = std::process::Command::new(old.join("ui")).arg("60").spawn().unwrap();
        for version in ["0.9.1", "0.9.2"] {
            w.publish(version, &PROGRAMS);
            w.install(true).unwrap();
        }
        let kept = PROGRAMS.iter().all(|p| old.join(p).exists());
        window.kill().unwrap();
        window.wait().unwrap();
        assert!(kept);
        assert_eq!(w.active().as_deref(), Some("0.9.2"));

        let elsewhere = w.places.home.join("elsewhere");
        write(&elsewhere.join("file"), b"mine").unwrap();
        symlink(&elsewhere, w.places.versions().join("linked")).unwrap();
        w.publish("0.9.3", &PROGRAMS);
        w.install(true).unwrap();
        assert!(!old.exists());
        assert!(elsewhere.join("file").exists());
        assert_eq!(fs::read_dir(w.places.versions()).unwrap().count(), 2);
    }

    #[test]
    fn a_check_without_a_new_version_writes_nothing() {
        let w = World::new("check");
        w.publish("0.9.0", &PROGRAMS);
        w.install(false).unwrap();
        fs::remove_file(w.places.desktop_entry()).unwrap();
        assert!(w.install(true).unwrap().contains("up to date"));
        assert!(!w.places.desktop_entry().exists());
        w.install(false).unwrap();
        assert!(w.places.desktop_entry().exists());

        w.publish("0.9.1", &PROGRAMS);
        let lock = w.places.lock().unwrap();
        assert!(w.install(true).unwrap_err().contains("another"));
        assert_eq!(w.active().as_deref(), Some("0.9.0"));
        drop(lock);
        w.install(true).unwrap();
        assert_eq!(w.active().as_deref(), Some("0.9.1"));
    }

    #[test]
    fn a_bad_release_changes_nothing() {
        let w = World::new("bad");
        w.publish("0.9.0", &PROGRAMS);
        w.install(false).unwrap();
        let still_works = |why: &str| {
            let error = w.install(true).unwrap_err();
            assert!(error.contains(why), "{error}");
            assert_eq!(w.active().as_deref(), Some("0.9.0"));
            assert_eq!(w.leftovers(), 0);
        };
        w.publish("0.9.1", &PROGRAMS);
        *w.files.lock().unwrap().get_mut("r.tar.gz").unwrap().last_mut().unwrap() ^= 1;
        still_works("damaged");
        w.publish("0.9.1", &PROGRAMS);
        w.files.lock().unwrap().get_mut("r.tar.gz").unwrap().truncate(40);
        still_works("damaged");
        w.files.lock().unwrap().remove("r.tar.gz");
        still_works("download failed");
        w.publish("0.9.1", &PROGRAMS[..2]);
        still_works("has no librakione.so");
        w.publish("0.8.0", &PROGRAMS);
        still_works("older");
        w.publish("0.9.1", &PROGRAMS);
        w.files.lock().unwrap().get_mut("release.bin").unwrap().push(b' ');
        still_works("not signed");
    }

    #[test]
    fn another_program_with_our_name_is_kept() {
        let w = World::new("foreign");
        w.publish("0.9.0", &PROGRAMS);
        write(&w.places.command(), b"theirs").unwrap();
        assert!(w.install(false).unwrap_err().contains("not from Rakione"));
        uninstall(&w.places, |_| true).unwrap();
        assert_eq!(fs::read(w.places.command()).unwrap(), b"theirs");
    }

    #[test]
    fn release_names_cannot_leave_the_folder() {
        let key = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let hash = "a".repeat(64);
        for (version, file, sha256) in [("0.9.0", "../x", &*hash), ("../0", "x", &*hash), ("0.9.0", "x", "/../"), ("0.9", "x", &*hash)] {
            let json = format!(r#"{{"version":"{version}","file":"{file}","size":1,"sha256":"{sha256}"}}"#);
            assert!(Release::verify(&signed(&key, &json), key.public_key().as_ref()).is_err(), "{json}");
        }
    }

    #[test]
    fn exec_is_quoted() {
        assert_eq!(exec(Path::new("/home/a b/50%/ui")), "\"/home/a b/50%%/ui\"");
        assert_eq!(exec(Path::new("/a$b/ui")), "\"/a\\\\$b/ui\"");
    }

    #[test]
    fn key_file_is_a_key_or_empty() {
        assert!(RELEASE_KEY.trim().is_empty() || decode_key(RELEASE_KEY).is_some());
        assert_eq!(decode_key(&"0f".repeat(32)), Some(vec![15; 32]));
        assert_eq!(decode_key(&"zz".repeat(32)), None);
    }

    #[test]
    fn openssl_signatures_are_accepted() {
        let key = decode_key("401e7ec7258a739ed77f8ec19178c24f37f9a2caddb97afafd7fcff325f24039").unwrap();
        let sig = "e671f602e7a8310773cad3eea6776283570ad937755218d18e9217af5e352272\
                   24516e70058db6b7b59109019c6e0afe8b3ebd18251cdb80bdc516329cfae40d";
        let sig: Vec<u8> = (0..128).step_by(2).map(|i| u8::from_str_radix(&sig[i..i + 2], 16).unwrap()).collect();
        let verify = |message: &[u8]| UnparsedPublicKey::new(&ED25519, &key).verify(message, &sig);
        assert!(verify(b"rakione release test\n").is_ok());
        assert!(verify(b"rakione release test").is_err());
    }
}
