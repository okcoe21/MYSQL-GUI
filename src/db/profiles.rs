use std::fs;
use std::path::PathBuf;
use serde::{Deserialize, Serialize};

const KEYRING_SERVICE: &str = "mysql-gui";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedProfile {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: String,
    pub username: String,
    pub require_ssl: bool,
}

pub fn validate_profile_input(
    name: &str,
    host: &str,
    port: &str,
    username: &str,
) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Profile name cannot be empty.".to_string());
    }
    if host.trim().is_empty() {
        return Err("Host cannot be empty.".to_string());
    }
    let port_num = port
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&p| p >= 1)
        .ok_or_else(|| "Invalid port number. Port must be between 1 and 65535.".to_string())?;
    let _ = port_num;
    if username.trim().is_empty() {
        return Err("Username cannot be empty.".to_string());
    }
    Ok(())
}

/// Deterministic, filesystem-safe keyring account identifier for a profile.
pub fn profile_id_for(name: &str, host: &str, port: &str, username: &str) -> String {
    let raw = format!(
        "{}|{}|{}|{}",
        name.trim().to_lowercase(),
        host.trim().to_lowercase(),
        port.trim(),
        username.trim()
    );
    // Simple FNV-1a 64-bit hash to avoid storing special characters in keyring keys
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in raw.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("profile-{:016x}", hash)
}

pub struct ProfileManager {
    file_path: PathBuf,
}

impl ProfileManager {
    pub fn new() -> Self {
        let base_dir = dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("mysql-gui");
        let _ = fs::create_dir_all(&base_dir);
        let file_path = base_dir.join("profiles.json");
        Self { file_path }
    }

    #[cfg(test)]
    pub fn with_path(file_path: PathBuf) -> Self {
        if let Some(parent) = file_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        Self { file_path }
    }

    pub fn load(&self) -> Vec<SavedProfile> {
        if let Ok(content) = fs::read_to_string(&self.file_path) {
            if let Ok(items) = serde_json::from_str::<Vec<SavedProfile>>(&content) {
                return items;
            }
        }
        Vec::new()
    }

    pub fn save_metadata(&self, profiles: &[SavedProfile]) -> Result<(), String> {
        let json = serde_json::to_string_pretty(profiles).map_err(|e| e.to_string())?;
        let tmp_path = self.file_path.with_extension("json.tmp");
        fs::write(&tmp_path, &json).map_err(|e| format!("Failed to write profiles: {}", e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp_path, &self.file_path)
            .map_err(|e| format!("Failed to finalize profiles file: {}", e))?;
        Ok(())
    }

    pub fn upsert(
        &self,
        name: &str,
        host: &str,
        port: &str,
        username: &str,
        password: &str,
        require_ssl: bool,
    ) -> Result<SavedProfile, String> {
        validate_profile_input(name, host, port, username)?;
        let id = profile_id_for(name, host, port, username);
        let profile = SavedProfile {
            id: id.clone(),
            name: name.trim().to_string(),
            host: host.trim().to_string(),
            port: port.trim().to_string(),
            username: username.trim().to_string(),
            require_ssl,
        };

        // Store password exclusively in the OS keyring — never in profiles.json
        if !password.is_empty() {
            let entry = keyring::Entry::new(KEYRING_SERVICE, &id)
                .map_err(|e| format!("OS keyring unavailable: {}", e))?;
            entry
                .set_password(password)
                .map_err(|e| format!("Failed to store password in OS keyring: {}", e))?;
        } else if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, &id) {
            let _ = entry.delete_credential();
        }

        let mut profiles = self.load();
        if let Some(existing) = profiles.iter_mut().find(|p| p.id == id) {
            *existing = profile.clone();
        } else {
            profiles.push(profile.clone());
        }
        self.save_metadata(&profiles)?;
        Ok(profile)
    }

    pub fn get_password(&self, id: &str) -> Result<String, String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, id)
            .map_err(|e| format!("OS keyring unavailable: {}", e))?;
        match entry.get_password() {
            Ok(pwd) => Ok(pwd),
            Err(keyring::Error::NoEntry) => Ok(String::new()),
            Err(e) => Err(format!("Failed to read password from OS keyring: {}", e)),
        }
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        let mut profiles = self.load();
        profiles.retain(|p| p.id != id);
        self.save_metadata(&profiles)?;
        if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, id) {
            let _ = entry.delete_credential();
        }
        Ok(())
    }
}

impl Default for ProfileManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_profile_input() {
        assert!(validate_profile_input("Local", "localhost", "3306", "root").is_ok());
        assert!(validate_profile_input("", "localhost", "3306", "root").is_err());
        assert!(validate_profile_input("Local", "", "3306", "root").is_err());
        assert!(validate_profile_input("Local", "localhost", "0", "root").is_err());
        assert!(validate_profile_input("Local", "localhost", "70000", "root").is_err());
        assert!(validate_profile_input("Local", "localhost", "3306", "").is_err());
    }

    #[test]
    fn test_profile_id_deterministic_and_distinct() {
        let id1 = profile_id_for("Local", "localhost", "3306", "root");
        let id2 = profile_id_for("local", "LOCALHOST", "3306", "root");
        let id3 = profile_id_for("Prod", "db.example.com", "3306", "admin");
        assert_eq!(id1, id2);
        assert_ne!(id1, id3);
        assert!(id1.starts_with("profile-"));
    }

    #[test]
    fn test_metadata_round_trip_without_password_field() {
        let tmp = std::env::temp_dir().join(format!(
            "mysql-gui-profiles-test-{}.json",
            std::process::id()
        ));
        let mgr = ProfileManager::with_path(tmp.clone());
        let p = SavedProfile {
            id: profile_id_for("Local", "127.0.0.1", "3306", "dev"),
            name: "Local".to_string(),
            host: "127.0.0.1".to_string(),
            port: "3306".to_string(),
            username: "dev".to_string(),
            require_ssl: true,
        };
        mgr.save_metadata(&[p.clone()]).unwrap();
        let raw = fs::read_to_string(&tmp).unwrap();
        assert!(!raw.contains("password"));
        let loaded = mgr.load();
        assert_eq!(loaded, vec![p]);
        let _ = fs::remove_file(&tmp);
    }
}
