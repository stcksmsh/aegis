#[cfg(not(test))]
use anyhow::Context;
#[cfg(not(test))]
use keyring::Entry;

#[cfg(not(test))]
const SERVICE: &str = "Aegis";

#[cfg(not(test))]
pub fn store_passphrase(drive_id: &str, passphrase: &str) -> anyhow::Result<()> {
    let entry = Entry::new(SERVICE, drive_id).context("create keychain entry")?;
    entry.set_password(passphrase).context("store passphrase")?;
    Ok(())
}

#[cfg(not(test))]
pub fn get_passphrase(drive_id: &str) -> anyhow::Result<Option<String>> {
    let entry = Entry::new(SERVICE, drive_id).context("create keychain entry")?;
    match entry.get_password() {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(err) => Err(err).context("load passphrase"),
    }
}

#[cfg(not(test))]
pub fn delete_passphrase(drive_id: &str) -> anyhow::Result<()> {
    let entry = Entry::new(SERVICE, drive_id).context("create keychain entry")?;
    match entry.delete_password() {
        Ok(_) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(err) => Err(err).context("delete passphrase"),
    }
}

// Tests never touch the computer's real keychain (and CI machines have none): an in-memory
// one, shared by all tests, so each test uses its own drive ids.
#[cfg(test)]
static TEST_KEYCHAIN: std::sync::Mutex<std::collections::BTreeMap<String, String>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(test)]
pub fn store_passphrase(drive_id: &str, passphrase: &str) -> anyhow::Result<()> {
    TEST_KEYCHAIN
        .lock()
        .unwrap()
        .insert(drive_id.to_string(), passphrase.to_string());
    Ok(())
}

#[cfg(test)]
pub fn get_passphrase(drive_id: &str) -> anyhow::Result<Option<String>> {
    Ok(TEST_KEYCHAIN.lock().unwrap().get(drive_id).cloned())
}

#[cfg(test)]
pub fn delete_passphrase(drive_id: &str) -> anyhow::Result<()> {
    TEST_KEYCHAIN.lock().unwrap().remove(drive_id);
    Ok(())
}
