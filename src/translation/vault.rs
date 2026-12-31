//! Portable credential record. Format 1 fixes all KDF parameters so that
//! untrusted file contents never control the cost of a password operation.
use super::{Outcome, Preferences, Service, endpoint};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use chacha20poly1305::{AeadInPlace, KeyInit, XChaCha20Poly1305, XNonce};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 8] = b"STVAULT\x01";
const HEADER: usize = 8 + 16 + 24;
const LIMIT: usize = 32 * 1024;
const LOCKED: &str = "无法解锁，请检查主密码或凭据文件";
const WRITE: &str = "未保存，请检查程序目录写入权限和剩余空间";
const RANDOM: &str = "系统随机源不可用，未保存凭据";

fn cipher(password: &str, salt: &[u8]) -> Outcome<XChaCha20Poly1305> {
    let params = Params::new(65536, 3, 4, Some(32)).map_err(|_| LOCKED)?;
    let mut key = Zeroizing::new([0u8; 32]);
    let mut blocks = Vec::new();
    blocks
        .try_reserve_exact(params.block_count())
        .map_err(|_| "可用内存不足，无法处理主密码")?;
    blocks.resize(params.block_count(), Block::default());
    let mut blocks = Zeroizing::new(blocks);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(password.as_bytes(), salt, &mut *key, &mut *blocks)
        .map_err(|_| LOCKED)?;
    Ok(XChaCha20Poly1305::new((&*key).into()))
}

fn read(path: &Path) -> Outcome<Option<Vec<u8>>> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(LOCKED),
    };
    let n = file.metadata().map_err(|_| LOCKED)?.len();
    if !(HEADER as u64 + 17..=LIMIT as u64).contains(&n) {
        return Err(LOCKED);
    }
    let mut data = Vec::with_capacity(n as usize);
    file.take(n + 1)
        .read_to_end(&mut data)
        .map_err(|_| LOCKED)?;
    if data.len() != n as usize || !data.starts_with(MAGIC) {
        return Err(LOCKED);
    }
    Ok(Some(data))
}

fn open(data: &[u8], password: &str, prefs: Preferences) -> Outcome<Service> {
    if password.is_empty() {
        return Err("请填写当前主密码");
    }
    let (header, body) = data.split_at(HEADER);
    let mut plain = Zeroizing::new(body.to_vec());
    cipher(password, &header[8..24])?
        .decrypt_in_place(XNonce::from_slice(&header[24..]), header, &mut *plain)
        .map_err(|_| LOCKED)?;
    let (url, token) = std::str::from_utf8(&plain)
        .map_err(|_| LOCKED)?
        .split_once('\0')
        .ok_or(LOCKED)?;
    if endpoint(&prefs.endpoint)?.as_str() != url {
        return Err("地址与加密凭据不符，请恢复原地址或重置凭据");
    }
    Service::new(prefs, Zeroizing::new(token.to_owned()))
}

pub fn unlock(path: &Path, password: &str, prefs: Preferences) -> Outcome<Service> {
    open(&read(path)?.ok_or(LOCKED)?, password, prefs)
}

fn seal(api: &Service, password: &str) -> Outcome<Vec<u8>> {
    if !api.has_token() || api.url.scheme() != "https" {
        return Err("加密保存需要 HTTPS 地址和 Token");
    }
    if password.trim().chars().count() < 8 {
        return Err("请使用至少 8 个字符的独立主密码");
    }
    let mut data = vec![0u8; HEADER];
    data[..8].copy_from_slice(MAGIC);
    getrandom::fill(&mut data[8..]).map_err(|_| RANDOM)?;
    let mut plain = Zeroizing::new(Vec::with_capacity(
        api.url.as_str().len() + 1 + api.token.len() + 16,
    ));
    plain.extend_from_slice(api.url.as_str().as_bytes());
    plain.push(0);
    plain.extend_from_slice(api.token.as_bytes());
    if plain.len() + HEADER + 16 > LIMIT {
        return Err("地址或 Token 过长");
    }
    cipher(password, &data[8..24])?
        .encrypt_in_place(XNonce::from_slice(&data[24..]), &data, &mut *plain)
        .map_err(|_| WRITE)?;
    data.extend_from_slice(&plain);
    Ok(data)
}

// Only the UI thread commits a completed job. Closing or locking the form
// drops the receiver, so a late worker can neither write nor unlock.
pub struct Prepared {
    old: Option<Vec<u8>>,
    encrypted: Vec<u8>,
    api: Service,
}
pub fn prepare(path: &Path, api: Service, current: &str, new: &str) -> Outcome<Prepared> {
    let old = read(path)?;
    let api = if let Some(bytes) = &old {
        let stored = open(bytes, current, api.prefs.clone())?;
        if api.has_token() { api } else { stored }
    } else {
        api
    };
    let encrypted = seal(&api, new)?;
    Ok(Prepared {
        old,
        encrypted,
        api,
    })
}
impl Prepared {
    pub fn commit(self, path: &Path) -> Outcome<Service> {
        if read(path)? != self.old {
            return Err("凭据文件已变化，请重新打开设置");
        }
        replace(path, &self.encrypted)?;
        Ok(self.api)
    }
}

pub fn replace(path: &Path, data: &[u8]) -> Outcome<()> {
    let mut suffix = [0u8; 16];
    getrandom::fill(&mut suffix).map_err(|_| RANDOM)?;
    let tmp = path.with_extension(format!("{:032x}.tmp", u128::from_le_bytes(suffix)));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|_| WRITE)?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(data)?;
        file.sync_all()?;
        drop(file);
        let mut check = Vec::new();
        File::open(&tmp)?
            .take(data.len() as u64 + 1)
            .read_to_end(&mut check)?;
        if check != data {
            return Err(std::io::Error::other("verification failed"));
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
        return Err(WRITE);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const PASS: &str = "独立 master passphrase";
    const TOKEN: &str = "sk-local-fixture";
    fn api() -> Service {
        Service::new(
            Preferences {
                endpoint: "https://example.org/v1".into(),
                model: "demo".into(),
                ..Default::default()
            },
            Zeroizing::new(TOKEN.into()),
        )
        .unwrap()
    }
    #[test]
    fn portable_record() {
        let base = std::env::temp_dir().join(format!("st-portable-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let first = base.join("secrets.bin");
        let p = api().prefs;
        let save = prepare(&first, api(), "", PASS).unwrap();
        assert!(!first.exists());
        save.commit(&first).unwrap();
        let data = fs::read(&first).unwrap();
        for s in [TOKEN, PASS, &p.endpoint] {
            assert!(!data.windows(s.len()).any(|b| b == s.as_bytes()));
        }
        let moved = base.join("迁移");
        fs::create_dir(&moved).unwrap();
        let path = moved.join("secrets.bin");
        fs::copy(&first, &path).unwrap();
        let recovered = unlock(&path, PASS, p.clone()).unwrap();
        assert!(recovered.token.as_str() == TOKEN);
        assert_eq!(unlock(&path, "wrong", p.clone()).err(), Some(LOCKED));
        for url in [
            "https://example.org/custom",
            "https://example.net/v1",
            "https://example.org:444/v1",
        ] {
            let mut altered = p.clone();
            altered.endpoint = url.into();
            assert!(unlock(&path, PASS, altered).is_err());
        }
        let next = "new passphrase";
        assert!(prepare(&path, api(), "bad", next).is_err());
        assert_eq!(fs::read(&path).unwrap(), data);
        let blank = Service::new(p.clone(), Zeroizing::default()).unwrap();
        prepare(&path, blank, PASS, next)
            .unwrap()
            .commit(&path)
            .unwrap();
        assert!(unlock(&path, PASS, p.clone()).is_err());
        assert!(unlock(&path, next, p.clone()).unwrap().token.as_str() == TOKEN);
        let changed = fs::read(&path).unwrap();
        assert_ne!(&changed[8..24], &data[8..24]);
        assert_ne!(&changed[24..HEADER], &data[24..HEADER]);
        for pos in [0, 7, 8, 24, HEADER, changed.len() - 1] {
            let mut bad = changed.clone();
            bad[pos] ^= 1;
            fs::write(&path, bad).unwrap();
            assert_eq!(unlock(&path, next, p.clone()).err(), Some(LOCKED));
        }
        for bad in [&data[..10], &vec![0; LIMIT + 1]] {
            fs::write(&path, bad).unwrap();
            assert_eq!(unlock(&path, next, p.clone()).err(), Some(LOCKED));
        }
        assert_eq!(fs::read_dir(&moved).unwrap().count(), 1);
        fs::remove_dir_all(base).unwrap();
    }
}
