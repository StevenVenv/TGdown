use super::parser::EntityInfo;

/// 根据字段名推断中文标签（用于翻译文件生成）
fn infer_field_label_zh(name: &str) -> String {
    // 常见字段名映射
    match name {
        "id" => "ID".to_string(),
        "title" | "name" => "名称".to_string(),
        "username" => "用户名".to_string(),
        "password" => "密码".to_string(),
        "nickname" => "昵称".to_string(),
        "email" => "邮箱".to_string(),
        "phone" | "phonenumber" | "mobile" => "电话".to_string(),
        "avatar" | "head_img" | "headimg" => "头像".to_string(),
        "status" => "状态".to_string(),
        "remark" | "description" | "desc" | "content" => "备注".to_string(),
        "sort" | "order_num" | "order" | "sort_order" => "排序".to_string(),
        "create_time" | "created_at" => "创建时间".to_string(),
        "update_time" | "updated_at" => "更新时间".to_string(),
        "create_by" | "created_by" => "创建人".to_string(),
        "update_by" | "updated_by" => "更新人".to_string(),
        "is_deleted" | "deleted" => "是否删除".to_string(),
        "sex" | "gender" => "性别".to_string(),
        "age" => "年龄".to_string(),
        "address" => "地址".to_string(),
        "url" | "link" | "href" => "链接".to_string(),
        "image" | "img" | "pic" | "picture" | "cover" | "photo" | "thumbnail" => "图片".to_string(),
        "file" | "attachment" => "文件".to_string(),
        "price" | "amount" | "cost" => "金额".to_string(),
        "count" | "num" | "quantity" | "qty" => "数量".to_string(),
        "total" => "合计".to_string(),
        "type" | "category" => "类型".to_string(),
        "level" => "级别".to_string(),
        "parent_id" | "parentid" | "pid" => "上级".to_string(),
        "key" | "code" => "编码".to_string(),
        "value" | "val" => "值".to_string(),
        "label" | "text" => "标签".to_string(),
        "icon" => "图标".to_string(),
        "path" | "route" => "路径".to_string(),
        "method" => "方法".to_string(),
        "permission" => "权限".to_string(),
        "role" => "角色".to_string(),
        "department" | "dept" => "部门".to_string(),
        "leader" => "领导".to_string(),
        "enabled" | "is_enabled" => "是否启用".to_string(),
        "disabled" | "is_disabled" => "是否禁用".to_string(),
        "visible" | "is_visible" => "是否可见".to_string(),
        "required" | "is_required" => "是否必填".to_string(),
        "start_time" | "begin_time" => "开始时间".to_string(),
        "end_time" | "finish_time" => "结束时间".to_string(),
        "expire_time" => "过期时间".to_string(),
        "duration" => "时长".to_string(),
        "rate" | "ratio" => "比率".to_string(),
        "weight" => "权重".to_string(),
        "size" => "大小".to_string(),
        "color" => "颜色".to_string(),
        "version" => "版本".to_string(),
        "source" => "来源".to_string(),
        "target" => "目标".to_string(),
        "action" => "操作".to_string(),
        "index" => "序号".to_string(),
        _ => {
            // snake_case → 去掉 _id/_code 后缀，按 _ 分割，尝试推断
            let clean = name
                .trim_end_matches("_id")
                .trim_end_matches("_code")
                .trim_end_matches("_type")
                .trim_end_matches("_name")
                .trim_end_matches("_time")
                .trim_end_matches("_at");
            if clean != name {
                // 递归推断去掉后缀后的部分
                let base = infer_field_label_zh(clean);
                if name.ends_with("_id") {
                    format!("{}ID", base)
                } else if name.ends_with("_code") {
                    format!("{}编码", base)
                } else if name.ends_with("_type") {
                    format!("{}类型", base)
                } else if name.ends_with("_name") {
                    format!("{}名称", base)
                } else if name.ends_with("_time") || name.ends_with("_at") {
                    format!("{}时间", base)
                } else {
                    base
                }
            } else {
                // 无法推断，把 snake_case 转为首字母大写作为兜底
                name.split('_')
                    .map(|s| {
                        let mut c = s.chars();
                        match c.next() {
                            None => String::new(),
                            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("")
            }
        }
    }
}

/// 根据字段名推断英文标签（用于翻译文件生成）
fn infer_field_label_en(name: &str) -> String {
    match name {
        "id" => "ID".to_string(),
        _ => {
            // snake_case → Title Case
            name.split('_')
                .map(|s| {
                    let mut c = s.chars();
                    match c.next() {
                        None => String::new(),
                        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        }
    }
}

/// 生成翻译片段内容（zh-CN 和 en）
pub(super) fn generate_locale_snippet(entity: &EntityInfo) -> (String, String) {
    // 已知的 menuuser 通用 key（不需要重复生成）
    let known_keys = [
        "index",
        "action",
        "username",
        "password",
        "role",
        "remark",
        "email",
        "createTime",
        "department",
        "status",
        "enable",
        "disable",
        "nickname",
        "phone",
        "sex",
        "leader",
        "account",
    ];

    let mut zh_lines = Vec::new();
    let mut en_lines = Vec::new();

    for f in &entity.fields {
        // 跳过已知通用 key 和主键
        if known_keys.contains(&f.name.as_str()) || f.is_primary_key {
            continue;
        }
        let zh_label = f
            .label
            .clone()
            .unwrap_or_else(|| infer_field_label_zh(&f.name));
        let en_label = infer_field_label_en(&f.name);
        zh_lines.push(format!(
            "    {}: {},",
            f.name,
            serde_json::to_string(&zh_label).unwrap_or_default()
        ));
        en_lines.push(format!(
            "    {}: {},",
            f.name,
            serde_json::to_string(&en_label).unwrap_or_default()
        ));
    }

    let zh_content = format!(
        "// ====== {} 翻译片段 ======\n// 请将以下内容合并到 src/locales/zh-CN.ts\n\n{}\n",
        entity.model_name,
        zh_lines.join("\n")
    );
    let en_content = format!(
        "// ====== {} Translation Snippet ======\n// Merge the following into src/locales/en.ts\n\n{}\n",
        entity.model_name,
        en_lines.join("\n")
    );

    (zh_content, en_content)
}
