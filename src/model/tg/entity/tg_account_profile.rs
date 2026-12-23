use sea_orm::entity::prelude::*;

/// Keep the public Telegram name separate from the unique local account alias.
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "tg_account_profile")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub account_id: i64,
    pub user_id: i64,
    pub display_name: String,
}

#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {
    #[sea_orm(
        belongs_to = "super::tg_account::Entity",
        from = "Column::AccountId",
        to = "super::tg_account::Column::Id"
    )]
    Account,
}

impl Related<super::tg_account::Entity> for Entity {
    fn to() -> RelationDef {
        Relation::Account.def()
    }
}

impl ActiveModelBehavior for ActiveModel {}
