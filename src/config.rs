pub mod appconfig;
use appconfig::AppConfig;
use once_cell::sync::Lazy;
pub static APPCOFIG: Lazy<AppConfig> = Lazy::new(self::AppConfig::init);
