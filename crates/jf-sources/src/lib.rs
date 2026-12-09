//! 招聘平台适配器（PRD 4.2，ARCHITECTURE 第 7 节）。
//!
//! M0 阶段定义平台注册表与基础元数据；BOSS 直聘（M2）与中华英才网（M4）适配器按里程碑实现。

use jf_core::domain::SourceId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceDescriptor {
    pub id: SourceId,
    pub name: String,
    pub login_url: String,
    pub enabled_in_mvp: bool,
}

/// 返回系统支持的招聘平台列表。
pub fn builtin_sources() -> Vec<SourceDescriptor> {
    vec![
        SourceDescriptor {
            id: SourceId("boss".into()),
            name: "BOSS 直聘".into(),
            login_url: "https://www.zhipin.com/web/user/".into(),
            enabled_in_mvp: true,
        },
        SourceDescriptor {
            id: SourceId("chinahr".into()),
            name: "中华英才网".into(),
            login_url: "https://www.chinahr.com/".into(),
            enabled_in_mvp: false,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_boss_and_chinahr() {
        let sources = builtin_sources();
        assert_eq!(sources.len(), 2);
        assert_eq!(sources[0].id, SourceId("boss".into()));
        assert!(sources[0].enabled_in_mvp);
        assert_eq!(sources[1].id, SourceId("chinahr".into()));
    }
}
