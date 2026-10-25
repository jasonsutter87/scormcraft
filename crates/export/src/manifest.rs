//! `imsmanifest.xml`: one organization with one item, one SCO that is the
//! whole course. Sequencing is left to the LMS's defaults except for saying
//! that the content reports its own completion and result, so a 2004 LMS
//! doesn't track them itself.

use podium_core::schema::Course;

/// A SCORM package's manifest, at the package root.
pub const PATH: &str = "imsmanifest.xml";

/// An xAPI package's manifest, at the package root.
pub const XAPI_PATH: &str = "tincan.xml";

/// Which package to make: SCORM or xAPI for an LMS, or a plain website.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// SCORM 1.2.
    Scorm12,
    /// SCORM 2004, 4th edition.
    Scorm2004,
    /// xAPI ("Tin Can"): the LMS launches the player with a Learning
    /// Record Store to report to (see `podium_player::xapi`).
    Xapi,
    /// A website: the same files with no manifest, for any web host. The
    /// player runs without an LMS, so nothing is tracked.
    Web,
}

impl Version {
    /// `scorm12`, `scorm2004` or `web`, as the API's `format` names them.
    pub fn parse(name: &str) -> Option<Version> {
        match name {
            "scorm12" => Some(Version::Scorm12),
            "scorm2004" => Some(Version::Scorm2004),
            "xapi" => Some(Version::Xapi),
            "web" => Some(Version::Web),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Version::Scorm12 => "scorm12",
            Version::Scorm2004 => "scorm2004",
            Version::Xapi => "xapi",
            Version::Web => "web",
        }
    }

    /// Where the package's manifest goes; a website has none.
    pub fn manifest_path(self) -> Option<&'static str> {
        match self {
            Version::Scorm12 | Version::Scorm2004 => Some(PATH),
            Version::Xapi => Some(XAPI_PATH),
            Version::Web => None,
        }
    }
}

/// The course's xAPI activity id, which its statements are about.
pub fn activity_id(course: &Course) -> String {
    format!("urn:podium:course:{}", course.id)
}

/// The manifest for a package holding `files`, whose launch file is
/// `index.html`. A website has none: empty. An xAPI manifest lists the
/// activity, not the files.
pub fn build(course: &Course, version: Version, files: &[&str]) -> String {
    let language = course.metadata.language.as_str();
    let title = course.metadata.title.resolve(language, language).unwrap_or("Course");
    let title = escape(if title.trim().is_empty() { "Course" } else { title });
    let id = escape(&format!("podium-{}", course.id));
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
        Version::Web => String::new(),
    }
}

/// A package path as a URL reference: anything but unreserved characters
/// and `/` is percent-encoded, so a file name with a space is still a URL.
fn href(path: &str) -> String {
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
fn escape(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r'))
        .map(|c| match c {
            '&' => "&amp;".to_owned(),
            '<' => "&lt;".to_owned(),
            '>' => "&gt;".to_owned(),
            '"' => "&quot;".to_owned(),
            c => c.to_string(),
        })
        .collect()
}
