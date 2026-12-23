use super::context::FieldValidation;
use super::parser::{camel_case, EntityInfo, FieldInfo, RelationInfo, RelationKind};
use serde_json::{json, Value};
use std::collections::HashMap;

/// 为单个字段生成独立 rules 对象中的一条规则
/// 例如: `  name: [{ required: true, message: t('menuuser.name') + t('button.required'), trigger: 'blur' }],`
/// 如果无规则则返回 None
pub(super) fn build_field_rules_entry(
    f: &FieldInfo,
    field_validation_map: &HashMap<String, FieldValidation>,
) -> Option<String> {
    let mut rules: Vec<String> = Vec::new();

    let fc = field_validation_map.get(&f.name);
    let is_required = fc.and_then(|c| c.required).unwrap_or(!f.is_optional);
    let min_len = fc.and_then(|c| c.min_length);
    let max_len = fc.and_then(|c| c.max_length);
    let pat = fc.and_then(|c| c.pattern.as_deref());
    let pat_msg = fc.and_then(|c| c.pattern_message.as_deref());

    if is_required {
        rules.push(format!("{{ required: true, message: t('menuuser.{}') + t('button.required'), trigger: 'blur' }}", f.name));
    }
    if let Some(min) = min_len {
        rules.push(format!(
            "{{ min: {}, message: t('menuuser.{}') + '不能少于{}个字符', trigger: 'blur' }}",
            min, f.name, min
        ));
    }
    if let Some(max) = max_len {
        rules.push(format!(
            "{{ max: {}, message: t('menuuser.{}') + '不能超过{}个字符', trigger: 'blur' }}",
            max, f.name, max
        ));
    }
    if let Some(pattern) = pat {
        let msg = pat_msg.unwrap_or("格式不正确");
        let pattern_literal = typescript_string_literal(pattern);
        let message_literal = typescript_string_literal(msg);
        rules.push(format!(
            "{{ pattern: new RegExp({}), message: {}, trigger: 'blur' }}",
            pattern_literal, message_literal
        ));
    }

    if rules.is_empty() {
        None
    } else {
        Some(format!("  {}: [{}],", f.name, rules.join(", ")))
    }
}

fn typescript_string_literal(value: &str) -> String {
    serde_json::Value::String(value.to_owned())
        .to_string()
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}
pub(super) fn build_frontend_context(
    entity: &EntityInfo,
    field_validation_map: &HashMap<String, FieldValidation>,
) -> Value {
    // ========== 前端模板展开的纯文本变量 ==========

    // 辅助函数：获取字段的实际组件类型（component_override 优先）
    let resolve_component = |f: &FieldInfo| -> String {
        if let Some(ref override_comp) = f.component_override {
            override_comp.clone()
        } else {
            f.frontend_component.clone()
        }
    };

    // list_columns: 表格列定义（前端不显示主键，由 index 列代替）
    let list_columns_text = entity.list_fields.iter()
        .filter(|f| !f.is_primary_key)
        .map(|f| {
            let label = format!("t('menuuser.{}')", f.name);
            let comp = resolve_component(f);
            let is_image = comp == "Upload" && ["image", "img", "avatar", "pic", "cover", "photo", "thumbnail"].iter().any(|kw| f.name.contains(kw));
            let sort_attr = if f.sortable { ",\n    sortable: true" } else { "" };
            if is_image {
                format!("  {{\n    field: '{}',\n    label: {},\n    width: 100{},{}    slots: {{\n      default: (data: any) => data.row.{} ? <ElImage style=\"width: 50px; height: 50px; border-radius: 4px\" src={{data.row.{}}} fit=\"cover\" /> : null \n    }}\n  }},", f.name, label, sort_attr, if f.sortable { "" } else { "\n    " }, f.name, f.name)
            } else {
                match comp.as_str() {
                    "DatePicker" => format!("  {{\n    field: '{}',\n    label: {},\n    width: 180{}\n  }},", f.name, label, sort_attr),
                    "Switch" => format!("  {{\n    field: '{}',\n    label: {},\n    width: 100{},{}    slots: {{\n      default: (data: any) => data.row.{} ? <el-tag type=\"success\">启用</el-tag> : <el-tag type=\"info\">禁用</el-tag>\n    }}\n  }},", f.name, label, sort_attr, if f.sortable { "" } else { "\n    " }, f.name),
                    "Select" | "Radio" => format!("  {{\n    field: '{}',\n    label: {},\n    width: 120{}\n  }},", f.name, label, sort_attr),
                    _ => format!("  {{\n    field: '{}',\n    label: {}{}\n  }},", f.name, label, sort_attr),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    // ========== BelongsTo 相关代码生成 ==========

    // 收集所有 BelongsTo 关系（去重）
    let mut seen_targets = Vec::new();
    let belongs_to_rels: Vec<&RelationInfo> = entity
        .belongs_to_fields
        .iter()
        .filter_map(|f| f.relation.as_ref())
        .filter(|r| matches!(r.kind, RelationKind::BelongsTo))
        .filter(|r| {
            if seen_targets.contains(&r.target_entity) {
                false
            } else {
                seen_targets.push(r.target_entity.clone());
                true
            }
        })
        .collect();

    // belongs_to_api_imports: 远程搜索 API import 语句
    let belongs_to_api_imports = belongs_to_rels
        .iter()
        .map(|r| {
            let target_api_dir = format!("{}/{}", r.target_module, r.target_model);
            format!(
                "import {{ Get{}List }} from '@/api/{}'",
                r.target_model, target_api_dir
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    // belongs_to_setup: remote-method 函数和响应式状态
    let belongs_to_setup = belongs_to_rels
        .iter()
        .map(|r| {
            let target_var = camel_case(&r.target_entity);
            let target_model = &r.target_model;
            let display_field = r.display_field.as_deref().unwrap_or("name");
            format!(
                r#"const {targetVar}List = ref<any[]>([])
const loading{targetModel} = ref(false)
const search{targetModel} = async (query: string) => {{
  loading{targetModel}.value = true
  try {{
    const res = await Get{targetModel}List({{ page_size: 50, {display_field}: query || undefined }})
    {targetVar}List.value = res.data.list || []
  }} finally {{
    loading{targetModel}.value = false
  }}
}}"#,
                targetVar = target_var,
                targetModel = target_model,
                display_field = display_field,
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n");

    // search_columns: 搜索表单 schema
    let search_columns_text = entity.searchable_fields.iter()
        .map(|f| {
            let comp = resolve_component(f);
            let component = match comp.as_str() {
                "DatePicker" => "DatePicker",
                "InputNumber" => "InputNumber",
                "Switch" => "Switch",
                "Select" => "Select",
                "Radio" => "Radio",
                _ => "Input",
            };
            if component == "Select" || component == "Radio" {
                let opts = sample_options_for_field(&f.name);
                format!("  {{\n    field: '{}',\n    label: t('menuuser.{}'),\n    component: '{}',\n    componentProps: {{\n      options: {}\n    }}\n  }},", f.name, f.name, component, opts)
            } else {
                format!("  {{\n    field: '{}',\n    label: t('menuuser.{}'),\n    component: '{}'\n  }},", f.name, f.name, component)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    // Upload 组件的 componentProps 模板（复用于必填/选填）
    let upload_comp_props = r#"{
      action: '/api/sys/upload',
      accept: 'image/*',
      limit: 1,
      headers: { Authorization: userStore.getTokenType + ' ' + userStore.getToken },
      on: {
        success: (response: any, uploadFile: any) => {
          uploadFile.url = response.data
        },
        exceed: () => {
          ElMessage.warning('最多只能上传1个文件')
        },
        beforeUpload: (rawFile: any) => {
          if (rawFile.size / 1024 / 1024 > 2) {
            ElMessage.error('文件大小不能超过2MB')
            return false
          }
          return true
        }
      },
      slots: {
        trigger: () => <el-button type='primary'>点击上传</el-button>,
        tip: () => <div style='color: #999; font-size: 12px'>只能上传图片文件，且不超过2MB</div>
      }
    }"#;

    // form_columns: 表单字段 schema
    let form_columns_text = entity
        .form_fields
        .iter()
        .map(|f| {
            let comp = resolve_component(f);
            let component = match comp.as_str() {
                "DatePicker" => "DatePicker",
                "InputNumber" => "InputNumber",
                "InputTextarea" => "InputTextarea",
                "Switch" => "Switch",
                "Select" => "Select",
                "Radio" => "Radio",
                "InputPassword" => "InputPassword",
                "Checkbox" => "Checkbox",
                "Upload" => "Upload",
                "Textarea" => "InputTextarea",
                "TimePicker" => "TimePicker",
                "DateTimePicker" => "DateTimePicker",
                _ => "Input",
            };
            let has_options = component == "Select" || component == "Radio";
            let is_belongs_to = has_options
                && f.relation.is_some()
                && matches!(f.relation.as_ref().unwrap().kind, RelationKind::BelongsTo);
            let is_upload = component == "Upload";

            if is_belongs_to {
                // BelongsTo 字段 → Select 远程搜索
                let rel = f.relation.as_ref().unwrap();
                let target_var = camel_case(&rel.target_entity);
                let target_model = &rel.target_model;
                format!(
                    "  {{\
    field: '{}',\
    label: t('menuuser.{}'),\
    component: 'Select',\
    componentProps: {{\
      remote: true,\
      remoteMethod: search{},\
      options: {}List\
    }}\
  }},",
                    f.name, f.name, target_model, target_var
                )
            } else if is_upload {
                // Upload 字段
                format!(
                    "  {{\
    field: '{}',\
    label: t('menuuser.{}'),\
    component: 'Upload',\
    componentProps: {}\
  }},",
                    f.name, f.name, upload_comp_props
                )
            } else if has_options {
                let opts = sample_options_for_field(&f.name);
                format!(
                    "  {{\
    field: '{}',\
    label: t('menuuser.{}'),\
    component: '{}',\
    componentProps: {{\
      options: {}\
    }}\
  }},",
                    f.name, f.name, component, opts
                )
            } else {
                format!(
                    "  {{\
    field: '{}',\
    label: t('menuuser.{}'),\
    component: '{}'\
  }},",
                    f.name, f.name, component
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    // form_rules: 独立验证规则对象
    let form_rules_entries: Vec<String> = entity
        .form_fields
        .iter()
        .filter_map(|f| build_field_rules_entry(f, field_validation_map))
        .collect();
    let form_rules_text = if form_rules_entries.is_empty() {
        String::new()
    } else {
        format!(
            "const rules = reactive({{\n{}\n}})",
            form_rules_entries.join("\n")
        )
    };

    // add_defaults: 新增时的默认值
    let add_defaults_text = entity
        .form_fields
        .iter()
        .map(|f| {
            let default = match f.base_type.as_str() {
                "i32" | "i64" | "u32" | "u64" => "0",
                "f32" | "f64" => "0",
                "bool" => "false",
                _ => "''",
            };
            format!("    {}: {},", f.name, default)
        })
        .collect::<Vec<_>>()
        .join("\n");

    // detail_fields: 详情展示字段
    let detail_fields_text = entity.detail_fields.iter()
        .map(|f| {
            let label = format!("t('menuuser.{}')", f.name);
            let comp = resolve_component(f);
            let name = &f.name;
            if comp == "Upload" && ["image", "img", "avatar", "pic", "cover", "photo", "thumbnail"].iter().any(|kw| name.contains(kw)) {
                format!(
                    "      <div class=\"detail-item\">\n        <span class=\"label\">{{{{ {} }}}}</span>\n        <span class=\"value\">\n          <ElImage v-if=\"currentRow.{}\" style=\"width: 100px; height: 100px; border-radius: 4px\" :src=\"currentRow.{}\" fit=\"cover\" />\n          <span v-else>-</span>\n        </span>\n      </div>",
                    label, name, name
                )
            } else if comp == "DatePicker" || comp == "DateTimePicker" {
                format!(
                    "      <div class=\"detail-item\">\n        <span class=\"label\">{{{{ {} }}}}</span>\n        <span class=\"value\">{{{{ formatToDateTime(currentRow.{}) }}}}</span>\n      </div>",
                    label, name
                )
            } else {
                format!(
                    "      <div class=\"detail-item\">\n        <span class=\"label\">{{{{ {} }}}}</span>\n        <span class=\"value\">{{{{ currentRow.{} }}}}</span>\n      </div>",
                    label, name
                )
            }
        })
        .collect::<Vec<_>>()
        .join("\n");

    // Upload 字段检测
    let upload_field_names: Vec<String> = entity
        .form_fields
        .iter()
        .filter(|f| {
            let comp = resolve_component(f);
            comp == "Upload"
        })
        .map(|f| f.name.clone())
        .collect();
    let has_upload_field = !upload_field_names.is_empty();

    // upload_watch_text: watch 中将字符串转为 Upload file-list 的代码
    let upload_watch_text = if has_upload_field {
        upload_field_names.iter()
            .map(|name| format!(
                "    if (currentRow.{name} && typeof currentRow.{name} === 'string') {{\n      currentRow.{name} = currentRow.{name}.split(',').filter(Boolean).map((url: string) => ({{ url, name: url.split('/').pop() || url, status: 'success' }}))\n    }}",
                name = name
            ))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };

    // upload_submit_text: submit 中将 file-list 转回字符串的代码
    let upload_submit_text = if has_upload_field {
        upload_field_names.iter()
            .map(|name| format!(
                "  if (formData.{name} && Array.isArray(formData.{name})) {{\n    formData.{name} = formData.{name}.map((f: any) => f.url || f.response?.data || f.name).filter(Boolean).join(',')\n  }}",
                name = name
            ))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };

    // upload_imports_text: Upload 需要的额外导入
    let upload_imports_text = if has_upload_field {
        "import { ElMessage } from 'element-plus'\nimport { useUserStore } from '@/store/modules/user'".to_string()
    } else {
        String::new()
    };

    // upload_setup_text: Upload 需要的 setup 代码
    let upload_setup_text = if has_upload_field {
        "const userStore = useUserStore()".to_string()
    } else {
        String::new()
    };

    json!({
        "list_columns": list_columns_text,
        "search_columns": search_columns_text,
        "form_columns": form_columns_text,
        "form_rules": form_rules_text,
        "add_defaults": add_defaults_text,
        "detail_fields": detail_fields_text,
        "belongs_to_api_imports": belongs_to_api_imports,
        "belongs_to_setup": belongs_to_setup,
        "has_upload_field": has_upload_field,
        "upload_watch_text": upload_watch_text,
        "upload_submit_text": upload_submit_text,
        "upload_imports_text": upload_imports_text,
        "upload_setup_text": upload_setup_text,
    })
}

/// 根据字段名生成示例 options（仅用于 Select/Radio 的 demo 数据）
fn sample_options_for_field(name: &str) -> &'static str {
    if name.contains("status")
        || name.contains("type")
        || name.contains("level")
        || name.contains("category")
    {
        "[\n      { label: '选项一', value: 1 },\n      { label: '选项二', value: 2 }\n    ]"
    } else {
        "[\n      { label: '选项一', value: 1 },\n      { label: '选项二', value: 2 },\n      { label: '选项三', value: 3 }\n    ]"
    }
}

#[cfg(test)]
mod tests {
    use super::{build_field_rules_entry, FieldValidation};
    use crate::common::codegen::parser::parse_entity_content;
    use std::collections::HashMap;

    #[test]
    fn validation_patterns_and_messages_are_escaped_for_typescript() {
        let entity_source = r#"
use sea_orm::entity::prelude::*;
#[derive(Clone, Debug, PartialEq, DeriveEntityModel)]
#[sea_orm(table_name = "test_rule")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: i64,
    pub name: String,
}
#[derive(Copy, Clone, Debug, EnumIter, DeriveRelation)]
pub enum Relation {}
impl ActiveModelBehavior for ActiveModel {}
"#;
        let entity = parse_entity_content(entity_source, "test_rule", "test");
        let field = entity
            .fields
            .iter()
            .find(|field| field.name == "name")
            .unwrap();
        let validations = HashMap::from([(
            field.name.clone(),
            FieldValidation {
                required: Some(false),
                min_length: None,
                max_length: None,
                pattern: Some("a/b'\n</script>".into()),
                pattern_message: Some("it's invalid".into()),
            },
        )]);

        let rule = build_field_rules_entry(field, &validations).unwrap();
        assert!(rule.contains(r#"new RegExp("a/b'\n\u003c/script\u003e")"#));
        assert!(rule.contains(r#"message: "it's invalid""#));
    }
}
