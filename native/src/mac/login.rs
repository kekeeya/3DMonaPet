//! Started at login: by a launch agent of the user's own, there or not, as the web
//! version of the app has it.

use std::path::PathBuf;

const NAME: &str = "MonaPet";
const IDENTIFIER: &str = "io.dollpal.monapet";

fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(format!("Library/LaunchAgents/{NAME}.plist"))
}

pub fn starts() -> bool {
    path().exists()
}

pub fn start(on: bool) {
    let done = if on { write() } else { std::fs::remove_file(path()) };
    if let Err(e) = done {
        eprintln!("MonaPet: could not change whether it starts at login: {e}");
    }
}

fn write() -> std::io::Result<()> {
    let (path, app) = (path(), std::env::current_exe()?.canonicalize()?);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(path, agent(&app.to_string_lossy()))
}

/// What the agent is, for an app there.
fn agent(app: &str) -> String {
    let app = app.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
  <dict>
  <key>Label</key>
  <string>{NAME}</string>
  <key>AssociatedBundleIdentifiers</key>
  <array><string>{IDENTIFIER}</string></array>
  <key>ProgramArguments</key>
  <array><string>{app}</string></array>
  <key>RunAtLoad</key>
  <true/>
  </dict>
</plist>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_names_the_app() {
        let agent = agent("/Applications/Cats & Co/MonaPet.app/Contents/MacOS/monapet");
        assert!(agent.contains("<string>/Applications/Cats &amp; Co/MonaPet.app/Contents/MacOS/monapet</string>"));
    }
}
