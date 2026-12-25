//! 运行配置。私钥材料由 drafftink-id 的 KeyRing 管理，本服务只从环境变量读取路径与 issuer。

use std::{env, path::PathBuf};

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: String,
    pub db_path: PathBuf,
    pub key_dir: PathBuf,
    pub issuer: String,
    pub audience: String,
    /// 身份服务地址；配置后启用网页用户名/密码登录代理。
    /// 未配置时仅支持 Bearer token（向后兼容独立部署）。
    pub id_base_url: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            bind: env::var("ADMIN_BIND").unwrap_or_else(|_| "127.0.0.1:8082".into()),
            db_path: env::var("ADMIN_DB_PATH")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("drafftink-admin.sqlite3")),
            key_dir: env::var("ID_KEY_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("drafftink-id-keys")),
            issuer: env::var("ID_ISSUER").unwrap_or_else(|_| "drafftink-id".into()),
            audience: "admin".to_owned(),
            id_base_url: env::var("ID_BASE_URL")
                .ok()
                .map(|s| s.trim_end_matches('/').to_owned())
                .filter(|s| !s.is_empty()),
        })
    }
}
