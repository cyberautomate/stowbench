//! Fails if StowBench could go online: if one of its libraries has code for
//! network connections, or if the finished app refers to the parts of Windows
//! that make them. `scripts/offline-test.ps1` watches the running app too.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Words that only code for network connections has.
const WORDS: [&str; 15] = [
    "TcpStream",
    "TcpListener",
    "UdpSocket",
    "ToSocketAddrs",
    "std::net",
    "core::net",
    "ws2_32",
    "wsock32",
    "winsock",
    "winhttp",
    "wininet",
    "urlmon",
    "getaddrinfo",
    "SOCK_STREAM",
    "Networking::",
];

/// Libraries that have some of those words, and were looked at by a person.
/// None of them makes a connection.
const LOOKED_AT: [(&str, &str); 7] = [
    ("libc", "describes every function of Unix systems"),
    ("log", "can write down an address that it is given"),
    ("serde", "can store an address that it is given"),
    ("serde_core", "can store an address that it is given"),
    ("serde_json", "has an example in its documentation"),
    ("windows", "describes all of Windows; see below"),
    ("windows-sys", "describes all of Windows; see below"),
];

/// Two libraries describe everything in Windows, but each piece has to be
/// switched on. The pieces for connections have one of these in their names.
const PIECES: [&str; 6] = ["Net", "Sock", "Http", "Inet", "Urlmon", "Web"];

struct Library {
    name: String,
    version: String,
    features: Vec<String>,
}

fn cargo(arguments: &[&str]) -> String {
    let output = Command::new(env!("CARGO"))
        .args(arguments)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    String::from_utf8(output.stdout).unwrap()
}

/// Everything that goes into the Windows app, whatever system this runs on.
fn libraries() -> Vec<Library> {
    let list = cargo(&[
        "tree",
        "--locked",
        "--target=x86_64-pc-windows-msvc",
        "--edges=normal",
        "--prefix=none",
        "--no-dedupe",
        "--format={p}|{f}",
    ]);
    let lines: BTreeSet<&str> = list.lines().collect();
    lines
        .into_iter()
        .map(|line| {
            let (package, features) = line.split_once('|').unwrap();
            let mut words = package.split(' ');
            Library {
                name: words.next().unwrap().to_owned(),
                version: words.next().unwrap().trim_start_matches('v').to_owned(),
                features: features.split(',').map(str::to_owned).collect(),
            }
        })
        .collect()
}

/// Where the source code of a library is.
fn folder_of(library: &Library, metadata: &serde_json::Value) -> PathBuf {
    let packages = metadata["packages"].as_array().unwrap();
    let package = packages
        .iter()
        .find(|package| {
            package["name"] == library.name.as_str()
                && package["version"] == library.version.as_str()
        })
        .unwrap();
    let manifest = Path::new(package["manifest_path"].as_str().unwrap());
    manifest.parent().unwrap().to_owned()
}

fn has_network_code(source: &str) -> Option<&'static str> {
    let source = source.to_lowercase();
    WORDS
        .into_iter()
        .find(|word| source.contains(&word.to_lowercase()))
}

/// Looks through the source code in a folder. Returns the file and the word.
fn search(folder: &Path) -> Option<(PathBuf, &'static str)> {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            // These do not go into the app.
            let name = path.file_name().unwrap().to_str().unwrap_or_default();
            if ["target", "tests", "examples", "benches"].contains(&name) {
                continue;
            }
            if let Some(found) = search(&path) {
                return Some(found);
            }
            continue;
        }
        let end = path.extension().and_then(|end| end.to_str());
        if end.is_some_and(|end| ["rs", "c", "cc", "cpp", "h"].contains(&end)) {
            let source = std::fs::read(&path).unwrap();
            if let Some(word) = has_network_code(&String::from_utf8_lossy(&source)) {
                return Some((path, word));
            }
        }
    }
    None
}

#[test]
fn no_library_can_make_connections() {
    let metadata = cargo(&[
        "metadata",
        "--locked",
        "--format-version=1",
        "--filter-platform=x86_64-pc-windows-msvc",
    ]);
    let metadata = serde_json::from_str(&metadata).unwrap();
    let libraries = libraries();
    // If this finds almost nothing, it is not looking in the right place.
    assert!(libraries.len() > 100);
    let mut problems = Vec::new();
    for library in &libraries {
        let name = &library.name;
        if name.starts_with("windows") {
            for piece in &library.features {
                if PIECES.iter().any(|word| piece.contains(word)) {
                    problems.push(format!("{name} is used with its piece {piece}"));
                }
            }
        }
        if LOOKED_AT.iter().any(|(known, _)| known == name) {
            continue;
        }
        if let Some((file, word)) = search(&folder_of(library, &metadata)) {
            problems.push(format!("{name} has {word} in {}", file.display()));
        }
    }
    assert!(
        problems.is_empty(),
        "StowBench must never go online, but these libraries could:\n{}",
        problems.join("\n")
    );
}

#[test]
fn network_code_is_recognized() {
    for source in [
        "let stream = TcpStream::connect(address)?;",
        "use std::net::{self, IpAddr};",
        "#[link(name = \"Ws2_32\")] extern \"system\" {}",
        "WinHttpOpen(agent, 0, null, null, 0)",
    ] {
        assert!(has_network_code(source).is_some(), "{source}");
    }
    assert_eq!(has_network_code("let mesh = Mesh::default();"), None);
}

/// The Windows app has the name of every part of Windows that it uses in it.
#[cfg(windows)]
#[test]
fn the_app_does_not_use_the_network_parts_of_windows() {
    let app = std::fs::read(env!("CARGO_BIN_EXE_stowbench")).unwrap();
    // Leaving out zeros finds names in both ways that Windows writes them.
    let app: Vec<u8> = app
        .into_iter()
        .filter(|&byte| byte != 0)
        .map(|byte| byte.to_ascii_lowercase())
        .collect();
    let has = |name: &str| {
        app.windows(name.len())
            .any(|bytes| bytes == name.as_bytes())
    };
    // Every app needs this one, so it shows that the search works.
    assert!(has("kernel32.dll"));
    let network = [
        "ws2_32", "wsock32", "mswsock", "winhttp", "wininet", "urlmon", "dnsapi", "iphlpapi",
    ];
    let found: Vec<_> = network.into_iter().filter(|name| has(name)).collect();
    assert!(found.is_empty(), "the app refers to {found:?}");
}
