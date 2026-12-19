use crate::model::prelude::*;
use serde::{Deserialize, Serialize};
use validator::Validate;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TgKeywordLibrary {
    #[serde(with = "i64_to_string")]
    pub id: i64,
    pub name: String,
    pub keywords: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize, Validate)]
pub struct TgKeywordLibrarySave {
    #[serde(default, with = "option_string_or_i64")]
    pub id: Option<i64>,
    #[validate(length(min = 1, max = 80))]
    pub name: String,
    #[validate(length(max = 100))]
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Validate)]
pub struct TgKeywordLibraryId {
    #[serde(with = "i64_to_string")]
    pub id: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TgKeywordLibraryList {
    pub list: Vec<TgKeywordLibrary>,
}
