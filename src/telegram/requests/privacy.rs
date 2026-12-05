use crate::lang::{keys, tr};
use serde_json::{Value, json};

/// Phase C2i: Everybody / Contacts / Nobody mapping for the two call
/// privacy settings. Telegram clients expose these as rule lists;
/// the three simple cases are `[AllowAll]`, `[AllowContacts]`,
/// `[RestrictAll]` (schema 1.8.67, `:8943`-`:8964`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyWho {
    Everybody,
    Contacts,
    Nobody,
}

impl PrivacyWho {
    /// The `userPrivacySettingRules` JSON for this choice.
    pub fn rules(self) -> Vec<Value> {
        let name = match self {
            PrivacyWho::Everybody => "userPrivacySettingRuleAllowAll",
            PrivacyWho::Contacts => "userPrivacySettingRuleAllowContacts",
            PrivacyWho::Nobody => "userPrivacySettingRuleRestrictAll",
        };
        vec![json!({"@type": name})]
    }

    /// Map server-returned rule constructor names back to the simple
    /// choice. TDLib evaluates rules in order (first match defines the
    /// setting) and pops trailing `userPrivacySettingRuleRestrictAll`
    /// (`PrivacyManager` / `UserPrivacySettingRules`) because default-deny
    /// applies when no rule matches. An empty list or one containing only
    /// known exception rules therefore means `Nobody`; an unknown rule
    /// constructor with no recognizable base rule still falls back to
    /// `None` ("Custom").
    pub fn from_rule_names(names: &[String]) -> Option<Self> {
        for name in names {
            match name.as_str() {
                "userPrivacySettingRuleAllowAll" => return Some(PrivacyWho::Everybody),
                "userPrivacySettingRuleAllowContacts" => return Some(PrivacyWho::Contacts),
                "userPrivacySettingRuleRestrictAll" => return Some(PrivacyWho::Nobody),
                _ => {}
            }
        }
        let all_known = names.iter().all(|name| {
            matches!(
                name.as_str(),
                "userPrivacySettingRuleAllowUsers"
                    | "userPrivacySettingRuleRestrictUsers"
                    | "userPrivacySettingRuleAllowChatMembers"
                    | "userPrivacySettingRuleRestrictChatMembers"
                    | "userPrivacySettingRuleAllowPremiumUsers"
                    | "userPrivacySettingRuleAllowBots"
                    | "userPrivacySettingRuleRestrictBots"
                    | "userPrivacySettingRuleRestrictContacts"
            )
        });
        all_known.then_some(PrivacyWho::Nobody)
    }

    pub fn label(self) -> &'static str {
        match self {
            PrivacyWho::Everybody => tr(keys::EDIT_PRIVACY_EVERYONE),
            PrivacyWho::Contacts => tr(keys::Q_PREFS_PRIVACY_CONTACTS),
            PrivacyWho::Nobody => tr(keys::Q_PREFS_PRIVACY_NOBODY),
        }
    }
}
