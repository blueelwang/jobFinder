//! 本地确定性简历基础提取（无需联网/AI，作为关闭 AI 或 AI 解析失败时的可靠兜底）。

use std::collections::HashSet;
use std::sync::OnceLock;

use jf_core::domain::Education;
use jf_core::profile::StructuredResume;
use regex::Regex;

/// 常见技术岗位技能词典：(规范展示名, 匹配关键字切片，均为小写)。
const SKILL_DICTIONARY: &[(&str, &[&str])] = &[
    // 编程语言
    ("Python", &["python"]),
    ("Go", &["golang", "go语言", "go "]),
    ("Rust", &["rust"]),
    ("Java", &["java"]),
    ("JavaScript", &["javascript", "js逆向", "es6"]),
    ("TypeScript", &["typescript"]),
    ("C++", &["c++", "cpp"]),
    ("C", &["c语言"]),
    ("C#", &["c#", "dotnet", ".net"]),
    ("PHP", &["php"]),
    ("Kotlin", &["kotlin"]),
    ("Swift", &["swift"]),
    ("Scala", &["scala"]),
    ("Shell", &["shell", "bash"]),
    ("SQL", &["sql"]),
    // 爬虫与逆向
    ("Scrapy", &["scrapy"]),
    ("Playwright", &["playwright"]),
    ("Selenium", &["selenium"]),
    ("Puppeteer", &["puppeteer"]),
    ("DrissionPage", &["drissionpage"]),
    ("Requests", &["requests"]),
    ("aiohttp", &["aiohttp"]),
    ("BeautifulSoup", &["beautifulsoup", "bs4"]),
    ("lxml", &["lxml", "xpath"]),
    ("Mitmproxy", &["mitmproxy"]),
    ("Charles", &["charles"]),
    ("Fiddler", &["fiddler"]),
    ("Frida", &["frida"]),
    ("Xposed", &["xposed"]),
    ("IDA Pro", &["ida pro", "idapro"]),
    (
        "JS逆向",
        &["js逆向", "js 逆向", "ast反混淆", "反混淆", "补环境"],
    ),
    (
        "App逆向",
        &[
            "app逆向",
            "app 逆向",
            "安卓逆向",
            "android逆向",
            "so逆向",
            "unidbg",
        ],
    ),
    ("反爬对抗", &["反爬", "反爬虫", "验证码", "代理池", "指纹"]),
    (
        "分布式爬虫",
        &["分布式爬虫", "scrapy-redis", "feapder", "gerapy"],
    ),
    // 后端与中间件
    ("Django", &["django"]),
    ("Flask", &["flask"]),
    ("FastAPI", &["fastapi"]),
    ("Tornado", &["tornado"]),
    ("Celery", &["celery"]),
    ("Spring Boot", &["spring boot", "springboot"]),
    ("Spring Cloud", &["spring cloud", "springcloud"]),
    ("Gin", &["gin"]),
    ("gRPC", &["grpc"]),
    ("Protobuf", &["protobuf"]),
    ("GraphQL", &["graphql"]),
    ("Nginx", &["nginx"]),
    ("Node.js", &["node.js", "nodejs"]),
    // 数据库与存储
    ("MySQL", &["mysql"]),
    ("PostgreSQL", &["postgresql", "postgres"]),
    ("Redis", &["redis"]),
    ("MongoDB", &["mongodb", "mongo"]),
    ("Elasticsearch", &["elasticsearch", "es集群"]),
    ("ClickHouse", &["clickhouse"]),
    ("SQLite", &["sqlite"]),
    ("HBase", &["hbase"]),
    ("Hive", &["hive"]),
    ("Spark", &["spark"]),
    ("Flink", &["flink"]),
    ("Hadoop", &["hadoop"]),
    ("Airflow", &["airflow"]),
    // 消息队列
    ("Kafka", &["kafka"]),
    ("RabbitMQ", &["rabbitmq"]),
    ("RocketMQ", &["rocketmq"]),
    // 前端与客户端
    ("React", &["react"]),
    ("Vue", &["vue", "vue3", "vue2"]),
    ("Next.js", &["next.js", "nextjs"]),
    ("Vite", &["vite"]),
    ("Webpack", &["webpack"]),
    ("Tailwind CSS", &["tailwind"]),
    ("HTML/CSS", &["html5", "css3"]),
    ("Electron", &["electron"]),
    ("Tauri", &["tauri"]),
    ("Flutter", &["flutter"]),
    ("Android", &["android", "安卓"]),
    ("iOS", &["ios"]),
    // 云原生与运维
    ("Linux", &["linux", "ubuntu", "centos"]),
    ("Docker", &["docker"]),
    ("Kubernetes", &["kubernetes", "k8s"]),
    ("Jenkins", &["jenkins"]),
    ("CI/CD", &["ci/cd", "gitlab ci", "github actions"]),
    ("Prometheus", &["prometheus"]),
    ("Grafana", &["grafana"]),
    ("AWS", &["aws"]),
    ("阿里云", &["阿里云"]),
    ("Git", &["git"]),
    // AI / 数据 / 测试
    ("PyTorch", &["pytorch"]),
    ("TensorFlow", &["tensorflow"]),
    ("LLM", &["大模型", "llm", "langchain", "rag", "agent"]),
    ("Pandas", &["pandas"]),
    ("NumPy", &["numpy"]),
    ("OpenCV", &["opencv"]),
    ("Pytest", &["pytest"]),
];

fn years_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:工作经验|工作年限|从业经验|开发经验|工作经历)[^\d\n]{0,8}(\d{1,2})\s*年|(\d{1,2})\s*\+?\s*年(?:以上)?[^\n，。；;]{0,16}(?:工作|开发|研发|从业|技术|经验)",
        )
        .expect("valid years regex")
    })
}

fn filename_years_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(\d{1,2})\s*年(?:以上)?").expect("valid filename years regex"))
}

fn title_line_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?:求职意向|期望职位|期望岗位|应聘职位|目标岗位|意向岗位)\s*[:：]\s*([^\n|｜/／]+)",
        )
        .expect("valid title regex")
    })
}

fn boss_filename_title_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"【([^_—\-\s】]+)").expect("valid boss filename regex"))
}

fn earliest_year_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(20\d{2}|199\d)\s*[.\-/年]\s*\d{0,2}\s*[-~至到—–]+\s*(?:至今|现在|20\d{2})")
            .expect("valid period regex")
    })
}

/// 从简历原文和可选文件名中做确定性的本地基础信息提取。
pub fn extract_basic_structured(raw_text: &str, file_name: Option<&str>) -> StructuredResume {
    let years_of_experience = extract_years(raw_text, file_name);
    let education = extract_education(raw_text);
    let target_titles = extract_target_titles(raw_text, file_name);
    let skills = extract_skills(raw_text);
    let summary = extract_summary(raw_text);

    StructuredResume {
        name: None,
        summary,
        years_of_experience,
        education,
        target_titles,
        skills,
        work_experiences: Vec::new(),
        projects: Vec::new(),
        educations: Vec::new(),
    }
}

fn extract_years(text: &str, file_name: Option<&str>) -> u8 {
    for caps in years_re().captures_iter(text) {
        let num = caps
            .get(1)
            .or_else(|| caps.get(2))
            .and_then(|m| m.as_str().parse::<u8>().ok());
        if let Some(y) = num
            && y <= 45
        {
            return y;
        }
    }

    if let Some(name) = file_name
        && let Some(caps) = filename_years_re().captures(name)
        && let Some(y) = caps.get(1).and_then(|m| m.as_str().parse::<u8>().ok())
        && y <= 45
    {
        return y;
    }

    // 回退：从经历时间段估算（如 2016.05 - 至今），排除过早的大学入学时间仅取较近跨度上限 30
    let mut min_start: Option<u32> = None;
    for caps in earliest_year_re().captures_iter(text) {
        if let Some(y) = caps.get(1).and_then(|m| m.as_str().parse::<u32>().ok())
            && (1995..=2026).contains(&y)
        {
            min_start = Some(min_start.map_or(y, |cur| cur.min(y)));
        }
    }
    if let Some(start) = min_start {
        let approx = 2026u32.saturating_sub(start).min(30);
        return u8::try_from(approx).unwrap_or(0);
    }

    0
}

fn extract_education(text: &str) -> Option<Education> {
    if text.contains("博士") || text.contains("Ph.D") || text.contains("PhD") {
        return Some(Education::Doctor);
    }
    if text.contains("硕士") || text.contains("研究生") {
        return Some(Education::Master);
    }
    if text.contains("本科") || text.contains("学士") || text.contains("统招本") {
        return Some(Education::Bachelor);
    }
    if text.contains("大专") || text.contains("专科") {
        return Some(Education::College);
    }
    None
}

fn extract_target_titles(text: &str, file_name: Option<&str>) -> Vec<String> {
    let mut titles = Vec::new();
    let mut seen = HashSet::new();

    for caps in title_line_re().captures_iter(text) {
        if let Some(m) = caps.get(1) {
            for part in m.as_str().split(&['、', ',', '，', ' '][..]) {
                let cleaned = part.trim();
                if cleaned.chars().count() >= 2
                    && cleaned.chars().count() <= 24
                    && !cleaned.contains("薪资")
                    && !cleaned.contains("面议")
                    && seen.insert(cleaned.to_lowercase())
                {
                    titles.push(cleaned.to_string());
                }
            }
        }
    }

    if let Some(name) = file_name
        && let Some(caps) = boss_filename_title_re().captures(name)
        && let Some(m) = caps.get(1)
    {
        let cleaned = m.as_str().trim();
        if cleaned.chars().count() >= 2
            && cleaned.chars().count() <= 24
            && seen.insert(cleaned.to_lowercase())
        {
            titles.push(cleaned.to_string());
        }
    }

    titles.truncate(5);
    titles
}

fn extract_skills(text: &str) -> Vec<String> {
    let lower = text.to_ascii_lowercase();
    let mut skills = Vec::new();
    let mut seen = HashSet::new();

    for &(canonical, aliases) in SKILL_DICTIONARY {
        let matched = aliases.iter().any(|&alias| {
            if alias.is_ascii()
                && alias.len() <= 4
                && alias.chars().all(|c| c.is_ascii_alphanumeric())
            {
                contains_ascii_token(&lower, alias)
            } else {
                lower.contains(alias)
            }
        });
        if matched && seen.insert(canonical) {
            skills.push(canonical.to_string());
        }
    }

    skills.truncate(25);
    skills
}

fn contains_ascii_token(haystack: &str, needle: &str) -> bool {
    let bytes = haystack.as_bytes();
    let mut offset = 0;
    while let Some(pos) = haystack[offset..].find(needle) {
        let start = offset + pos;
        let end = start + needle.len();
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        offset = start + 1;
    }
    false
}

fn extract_summary(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();

    // 优先截取「个人优势 / 自我评价 / 专业技能」下方 1~3 句
    for (idx, line) in lines.iter().enumerate() {
        if line.len() <= 24
            && (line.contains("个人优势")
                || line.contains("自我评价")
                || line.contains("个人简介")
                || line.contains("核心优势"))
        {
            let body: Vec<&str> = lines[idx + 1..]
                .iter()
                .copied()
                .take(3)
                .filter(|l| l.chars().count() >= 6)
                .collect();
            if !body.is_empty() {
                let joined = body.join(" ");
                return Some(truncate_chars(&joined, 180));
            }
        }
    }

    // 回退：取较长的有意义正文行拼成简要概述
    let snippet: Vec<&str> = lines
        .into_iter()
        .filter(|l| l.chars().count() >= 10 && !l.contains("[已脱敏"))
        .take(2)
        .collect();
    if snippet.is_empty() {
        None
    } else {
        Some(truncate_chars(&snippet.join(" "), 160))
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let mut out: String = s.chars().take(max_chars).collect();
    if s.chars().count() > max_chars {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_years_education_skills_and_title_from_chinese_resume() {
        let sample = "\
期望职位：爬虫工程师 / 数据采集专家
学历：本科（计算机科学与技术）
个人优势
10年 Python 分布式爬虫与反爬对抗经验，精通 Scrapy、Playwright、Frida、JS逆向与 Redis / MySQL / Docker。
工作经历
2016.05 - 至今 某互联网公司 高级爬虫工程师";

        let s = extract_basic_structured(
            sample,
            Some("【爬虫工程师_北京 15-30K】吴先生 10年以上.pdf"),
        );
        assert_eq!(s.years_of_experience, 10);
        assert_eq!(s.education, Some(Education::Bachelor));
        assert!(s.target_titles.iter().any(|t| t.contains("爬虫工程师")));
        assert!(s.skills.contains(&"Python".to_string()));
        assert!(s.skills.contains(&"Scrapy".to_string()));
        assert!(s.skills.contains(&"Playwright".to_string()));
        assert!(s.skills.contains(&"JS逆向".to_string()));
        assert!(s.skills.contains(&"Redis".to_string()));
        assert!(s.summary.as_deref().unwrap_or("").contains("分布式爬虫"));
    }

    #[test]
    fn avoids_false_positive_short_ascii_skill_inside_other_words() {
        let sample = "负责项目管理与产品设计，使用 git 协作";
        let s = extract_basic_structured(sample, None);
        assert!(s.skills.contains(&"Git".to_string()));
        assert!(!s.skills.contains(&"Go".to_string()));
        assert!(!s.skills.contains(&"C".to_string()));
    }
}
