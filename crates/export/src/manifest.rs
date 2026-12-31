//! `imsmanifest.xml`: one organization with one item, one SCO that is the
//! whole course. Sequencing is left to the LMS's defaults except for saying
//! that the content reports its own completion and result, so a 2004 LMS
//! doesn't track them itself.

use scormcraft_core::schema::{Course, LocalizedString};

/// A SCORM package's manifest, at the package root.
pub const PATH: &str = "imsmanifest.xml";

/// An xAPI package's manifest, at the package root.
pub const XAPI_PATH: &str = "tincan.xml";

/// A cmi5 package's course structure, at the package root.
pub const CMI5_PATH: &str = "cmi5.xml";

/// Which package to make: SCORM, xAPI or cmi5 for an LMS, or a plain website.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// SCORM 1.2.
    Scorm12,
    /// SCORM 2004, 4th edition.
    Scorm2004,
    /// xAPI ("Tin Can"): the LMS launches the player with a Learning
    /// Record Store to report to (see `scormcraft_player::xapi`).
    Xapi,
    /// cmi5: xAPI with rules for the LMS and the course to keep (see
    /// `scormcraft_player::cmi5`).
    Cmi5,
    /// Common Cartridge: the course as pages and quizzes of the LMS's own
    /// (see `crate::cartridge`). It holds no player.
    CommonCartridge,
    /// A website: the same files with no manifest, for any web host. The
    /// player runs without an LMS, so nothing is tracked.
    Web,
    /// For inside another app, with `sdk/embed`: the course as SCORM 2004 in a
    /// folder of its own, and beside it what shows it (see `crate::widget`).
    Embed,
}

impl Version {
    /// `scorm12`, `scorm2004`, `xapi`, `cmi5`, `imscc`, `web` or `embed`, as the API's `format` names them.
    pub fn parse(name: &str) -> Option<Version> {
        match name {
            "scorm12" => Some(Version::Scorm12),
            "scorm2004" => Some(Version::Scorm2004),
            "xapi" => Some(Version::Xapi),
            "cmi5" => Some(Version::Cmi5),
            "imscc" => Some(Version::CommonCartridge),
            "web" => Some(Version::Web),
            "embed" => Some(Version::Embed),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Version::Scorm12 => "scorm12",
            Version::Scorm2004 => "scorm2004",
            Version::Xapi => "xapi",
            Version::Cmi5 => "cmi5",
            Version::CommonCartridge => "imscc",
            Version::Web => "web",
            Version::Embed => "embed",
        }
    }

    /// The end of the package's file name, which tells an LMS what it is.
    pub fn file_ending(self) -> String {
        match self {
            Version::CommonCartridge => ".imscc".into(),
            other => format!("-{}.zip", other.name()),
        }
    }

    /// Where the package's manifest goes; a website has none.
    pub fn manifest_path(self) -> Option<&'static str> {
        match self {
            Version::Scorm12 | Version::Scorm2004 | Version::CommonCartridge => Some(PATH),
            Version::Xapi => Some(XAPI_PATH),
            Version::Cmi5 => Some(CMI5_PATH),
            Version::Web | Version::Embed => None,
        }
    }
}

/// The course's xAPI activity id, which its statements are about.
pub fn activity_id(course: &Course) -> String {
    course.activity_id()
}

/// The manifest for a package holding `files`, whose launch file is
/// `index.html`. A website has none: empty. An xAPI or cmi5 manifest
/// lists the activity, not the files.
pub fn build(course: &Course, version: Version, files: &[&str]) -> String {
    let language = course.metadata.language.as_str();
    let title = course.metadata.title.resolve(language, language).unwrap_or("Course");
    let title = escape(if title.trim().is_empty() { "Course" } else { title });
    let id = escape(&format!("scormcraft-{}", course.id));
    let mut file_tags = String::new();
    for f in files {
        file_tags.push_str(&format!("      <file href=\"{}\"/>\n", escape(&href(f))));
    }
    let head = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
    match version {
        Version::Scorm12 => format!(
            r#"{head}
<manifest identifier="{id}" version="1.0"
    xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2"
    xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
    xsi:schemaLocation="http://www.imsproject.org/xsd/imscp_rootv1p1p2 imscp_rootv1p1p2.xsd http://www.imsglobal.org/xsd/imsmd_rootv1p2p1 imsmd_rootv1p2p1.xsd http://www.adlnet.org/xsd/adlcp_rootv1p2 adlcp_rootv1p2.xsd">
  <metadata>
    <schema>ADL SCORM</schema>
    <schemaversion>1.2</schemaversion>
  </metadata>
  <organizations default="ORG-1">
    <organization identifier="ORG-1">
      <title>{title}</title>
      <item identifier="ITEM-1" identifierref="RES-1" isvisible="true">
        <title>{title}</title>
      </item>
    </organization>
  </organizations>
  <resources>
    <resource identifier="RES-1" type="webcontent" adlcp:scormtype="sco" href="index.html">
{file_tags}    </resource>
  </resources>
</manifest>
"#
        ),
        Version::Scorm2004 => format!(
            r#"{head}
<manifest identifier="{id}" version="1.0"
    xmlns="http://www.imsglobal.org/xsd/imscp_v1p1"
    xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_v1p3"
    xmlns:adlseq="http://www.adlnet.org/xsd/adlseq_v1p3"
    xmlns:adlnav="http://www.adlnet.org/xsd/adlnav_v1p3"
    xmlns:imsss="http://www.imsglobal.org/xsd/imsss"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"
    xsi:schemaLocation="http://www.imsglobal.org/xsd/imscp_v1p1 imscp_v1p1.xsd http://www.adlnet.org/xsd/adlcp_v1p3 adlcp_v1p3.xsd http://www.adlnet.org/xsd/adlseq_v1p3 adlseq_v1p3.xsd http://www.adlnet.org/xsd/adlnav_v1p3 adlnav_v1p3.xsd http://www.imsglobal.org/xsd/imsss imsss_v1p0.xsd">
  <metadata>
    <schema>ADL SCORM</schema>
    <schemaversion>2004 4th Edition</schemaversion>
  </metadata>
  <organizations default="ORG-1">
    <organization identifier="ORG-1" structure="hierarchical">
      <title>{title}</title>
      <item identifier="ITEM-1" identifierref="RES-1" isvisible="true">
        <title>{title}</title>
        <imsss:sequencing>
          <imsss:deliveryControls tracked="true" completionSetByContent="true" objectiveSetByContent="true"/>
        </imsss:sequencing>
      </item>
    </organization>
  </organizations>
  <resources>
    <resource identifier="RES-1" type="webcontent" adlcp:scormType="sco" href="index.html">
{file_tags}    </resource>
  </resources>
</manifest>
"#
        ),
        Version::Xapi => {
            let activity = escape(&activity_id(course));
            let lang = escape(language);
            format!(
                r#"{head}
<tincan xmlns="http://projecttincan.com/tincan.xsd">
  <activities>
    <activity id="{activity}" type="http://adlnet.gov/expapi/activities/course">
      <name lang="{lang}">{title}</name>
      <launch lang="{lang}">index.html</launch>
    </activity>
  </activities>
</tincan>
"#
            )
        }
        Version::Cmi5 => cmi5(course),
        // A cartridge writes its own as it goes, and a website has none.
        Version::CommonCartridge | Version::Web | Version::Embed => String::new(),
    }
}

/// `cmi5.xml`: the course, with one assignable unit that is all of it. The
/// LMS counts it done once it is completed and, when it is graded, passed.
fn cmi5(course: &Course) -> String {
    let id = escape(&activity_id(course));
    let own = course.metadata.language.as_str();
    let name = |s: &LocalizedString, lang: &str| s.get(lang).map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
    let title = |lang: &str| name(&course.metadata.title, lang);
    let first = title(own).unwrap_or_else(|| "Course".to_owned());
    // In each of the course's languages that has it, the course's own first.
    let texts = |tag: &str, pad: &str, of: &dyn Fn(&str) -> Option<String>, own_text: &str| {
        let mut out = format!("{pad}<{tag}>\n");
        for lang in course.languages() {
            let lang = lang.as_str();
            let text = if lang == own { Some(own_text.to_owned()) } else { of(lang) };
            if let Some(text) = text {
                out.push_str(&format!("{pad}  <langstring lang=\"{}\">{}</langstring>\n", escape(lang), escape(&text)));
            }
        }
        out + &format!("{pad}</{tag}>\n")
    };
    // A description is required: the title stands in for one.
    let about = |lang: &str| course.metadata.description.as_ref().and_then(|d| name(d, lang));
    let about_own = about(own).unwrap_or_else(|| first.clone());
    let named = |pad: &str| texts("title", pad, &title, &first) + &texts("description", pad, &about, &about_own);
    let rules = if course.is_judged() {
        // To four decimals, never above what the course itself asks for.
        let mastery = (course.scoring.passing_score * 100.0 + 1e-6).floor() / 10_000.0;
        format!("moveOn=\"CompletedAndPassed\" masteryScore=\"{mastery}\"")
    } else {
        "moveOn=\"Completed\"".to_owned()
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<courseStructure xmlns="https://w3id.org/xapi/profiles/cmi5/v1/CourseStructure.xsd">
  <course id="{id}">
{}  </course>
  <au id="{id}/au" {rules} launchMethod="AnyWindow" activityType="http://adlnet.gov/expapi/activities/course">
{}    <url>index.html</url>
  </au>
</courseStructure>
"#,
        named("    "),
        named("    ")
    )
}

/// A package path as a URL reference: anything but unreserved characters
/// and `/` is percent-encoded, so a file name with a space is still a URL.
pub(crate) fn href(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Text for an XML attribute or element. Characters XML 1.0 can't carry at
/// all (most control characters) are dropped.
pub(crate) fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| (!c.is_control() && !matches!(c, '\u{FFFE}' | '\u{FFFF}')) || matches!(c, '\t' | '\n' | '\r'))
        .map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            c => c.to_string(),
        })
        .collect()
}
