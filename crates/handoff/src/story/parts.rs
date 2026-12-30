//! The parts every project has whatever is in it: one theme with one master
//! and one blank layout, plain defaults, and a player with the buttons ours has.

use std::collections::HashMap;
use std::io::Cursor;

use base64::Engine;
use scormcraft_core::Id;

use crate::guid::{Guids, NONE};
use super::{words, HEAD, WHEN};
use crate::color::Rgba;
use crate::flat::Deck;
use crate::xml::esc;

/// The part of a look that says nothing: every value is "as it was".
pub const PLAIN: &str = "<lineStyle w=\"0\" scale=\"1\" cap=\"def\" join=\"def\" dash=\"cstm\" cmpnd=\"cstm\"><arrow scale=\"1\"><begin type=\"def\" sz=\"def\" /><end type=\"def\" sz=\"def\" /></arrow></lineStyle>\
<shdw sz=\"-3.40282347E+38\" blur=\"-3.40282347E+38\" angle=\"-3.40282347E+38\" dist=\"-3.40282347E+38\"><preset val=\"cstm\" mode=\"cstm\" /><clr /></shdw>\
<frmt3d material=\"none\" lighting=\"none\" angle=\"0\"><bevel top=\"cstm\" bottom=\"none\"><topSz w=\"0\" h=\"0\" /><bottomSz w=\"0\" h=\"0\" /></bevel><depth val=\"0\"><clr /></depth>\
<contour sz=\"0\"><clr><srgbClr val=\"000000\" /></clr></contour></frmt3d><rot3d x=\"0\" y=\"0\" z=\"0\" pers=\"0\" flat=\"false\" dist=\"0\" />";

pub const NO_SHADOW: &str = "<shdw sz=\"100\" blur=\"5\" angle=\"90\" dist=\"5\"><preset val=\"noShdw\" mode=\"noShdw\" /><clr><srgbClr val=\"000000\" /><alpha val=\"43137\" /></clr></shdw>";

const VERSION: &str = "3.15.15453.0";

/// The layout a layout or a master says it has, in every file seen.
const NO_LAYOUT: &str = "7f817a98-1fec-49af-97a0-9a010cd18ba4";

pub fn app() -> String {
    format!("{HEAD}<Properties><Company></Company><Application>Articulate Storyline</Application><AppVersion>{VERSION}</AppVersion></Properties>")
}

pub fn view() -> String {
    format!(
        "{HEAD}<viewPr><cSldViewPr showGrid=\"false\" snapToGrid=\"false\" snapToObjects=\"true\" showGuides=\"true\" showSmartGuides=\"true\" lockGuides=\"false\"><guideLst><vert /><horz /></guideLst></cSldViewPr><gridSpacing cx=\"8\" cy=\"8\" /></viewPr>"
    )
}

pub fn core(deck: &Deck) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><coreProperties xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xmlns=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\"><dcterms:created xsi:type=\"dcterms:W3CDTF\">{WHEN}Z</dcterms:created><dc:creator>{0}</dc:creator><dc:identifier>Storyline</dc:identifier>\
         <lastModifiedBy>{0}</lastModifiedBy><dcterms:modified xsi:type=\"dcterms:W3CDTF\">{WHEN}Z</dcterms:modified><revision>3.0</revision><dc:title>{1}</dc:title><version>3.0</version></coreProperties>",
        esc(&deck.author),
        esc(&deck.title)
    )
}

pub fn theme(g: &mut Guids, library: &str, master: &str) -> String {
    format!(
        "{HEAD}<theme g=\"{}\" verG=\"{}\" name=\"SCORMCraft\" displayIdx=\"0\" appName=\"Storyline, Version={VERSION}, Culture=neutral, PublicKeyToken=d5318c866ad944b5\" type=\"internal\"><assetLst>{library}</assetLst><mstrIdLst><sldId>{master}</sldId></mstrIdLst></theme>",
        g.next(),
        g.next()
    )
}

/// What a master and a layout have in common, up to their objects.
fn sheet(g: &mut Guids, name: &str, role: &str, internal: &str, extra: &str, trans: &str, background: &str) -> String {
    let ids: Vec<String> = (0..7).map(|_| g.next()).collect();
    format!(
        " g=\"{}\" verG=\"{}\" timeManagerVisibilityLocked=\"false\" typeName=\"\" id=\"0\" state=\"0\" showMasterSp=\"{}\" name=\"{}\" role=\"{role}\" resetMode=\"auto\" layoutG=\"{NO_LAYOUT}\" stateG=\"{NONE}\" showPlay=\"false\" \
         clrScheme=\"def\" isDrawingThemeUpgraded=\"true\" assetG=\"{NONE}\" backVis=\"trans\" layoutType=\"Content\" hideToc=\"false\" internalG=\"{internal}\" copyG=\"{}\" useCnt=\"0\"{extra}>\
         <tmProps g=\"{}\" verG=\"{}\" cur=\"0\" min=\"5000\" visible=\"true\" hideAll=\"false\"><markers nextId=\"0\" /></tmProps><tmCtxLst version=\"1\"><tmCtx g=\"{}\" verG=\"{}\" start=\"0\" dur=\"3000\" min=\"3000\" max=\"0\" \
         hasMax=\"false\" alwysShw=\"false\" untilEnd=\"false\" assetStart=\"0\" name=\"\" /></tmCtxLst><sz w=\"0\" h=\"0\" />{trans}<bg>{background}{PLAIN}</bg>",
        ids[0],
        ids[1],
        extra.is_empty(),
        esc(name),
        ids[2],
        ids[3],
        ids[4],
        ids[5],
        ids[6]
    )
}

const SHEET_SIZE: &str = "<szCalc mode=\"scale\" fillA=\"tl\" v=\"1\"><cropRect l=\"0\" t=\"0\" r=\"0\" b=\"0\" /><currSz w=\"0\" h=\"0\" /><lastSz w=\"0\" h=\"0\" /></szCalc>";

pub fn layout(g: &mut Guids, internal: &str) -> String {
    let top = sheet(g, "Blank", "Blank", internal, "", "<trans />", "<noFill />");
    format!("{HEAD}<layout{top}<shapeLst /><trigLst /><note></note>{SHEET_SIZE}</layout>")
}

pub fn master(g: &mut Guids, deck: &Deck, internal: &str, layout: &str) -> String {
    let c = |name: &str| deck.colors.get(name).copied().unwrap_or(crate::color::BLACK).hex();
    let top = sheet(g, "SCORMCraft", "Content", internal, " preserve=\"false\"", "<trans />", &format!("<solidFill><clr><srgbClr val=\"{}\" /></clr></solidFill>", c("background")));
    let mut colors = String::new();
    for (slot, name) in [
        ("dk1", "text"),
        ("lt1", "background"),
        ("dk2", "textLight"),
        ("lt2", "surface"),
        ("accent1", "primary"),
        ("accent2", "secondary"),
        ("accent3", "accent"),
        ("accent4", "success"),
        ("accent5", "warning"),
        ("accent6", "error"),
        ("hlink", "primary"),
        ("folHlink", "secondary"),
        ("control1", "primary"),
        ("custom1", "primary"),
        ("custom2", "accent"),
    ] {
        colors.push_str(&format!("<{slot}><srgbClr val=\"{}\" /></{slot}>", c(name)));
    }
    format!(
        "{HEAD}<master{top}<shapeLst /><trigLst /><clrLst name=\"SCORMCraft\">{colors}</clrLst><note></note>{SHEET_SIZE}<fonts name=\"SCORMCraft\" major=\"{}\" minor=\"{}\" /><layoutIdLst><sldId>{layout}</sldId></layoutIdLst></master>",
        esc(&deck.heading),
        esc(&deck.body)
    )
}

pub fn styles(g: &mut Guids) -> String {
    let filled = "<solidFill><clr><schemeClr val=\"accent1\" /></clr></solidFill><noLine />";
    let light = "<foreClr><schemeClr val=\"lt1\" /></foreClr>";
    format!(
        "{HEAD}<defStyles><defStyle name=\"TextBox\">{PLAIN}</defStyle><defStyle clrSchmOvr=\"lt\" qsG=\"{}\" name=\"Button\">{filled}{PLAIN}{light}<defaultFont sz=\"14\" style=\"Bold\" /></defStyle>\
         <defStyle clrSchmOvr=\"lt\" qsG=\"{}\" name=\"DrawingShape\">{filled}{PLAIN}{light}</defStyle></defStyles>",
        g.next(),
        g.next()
    )
}

/// How the project was last published, as Storyline keeps it.
pub fn publish(g: &mut Guids, title: &str) -> String {
    let (id, title) = (g.next(), esc(title));
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-16\"?><state xmlns:p=\"urn:proj\"><publish activetargetindex=\"0\" activetargetindexprefix=\"web_\" p:directory=\"\" /><WebTarget p:html5=\"1\" p:ios=\"1\" p:offline=\"1\" />\
         <ao reporting=\"2\" minviewcount=\"2147483647\" url=\"\" user=\"\" pwd=\"\" savepwd=\"0\" manual=\"0\" manualfolder=\"\" uuid=\"{id}\" resumereporting=\"0\" /><AOTarget p:html5=\"1\" p:ios=\"1\" p:offline=\"1\" />\
         <LmsTarget p:html5=\"1\" p:ios=\"0\" p:offline=\"1\" /><lms xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" type=\"Scorm1_2\" edition=\"Edition2\" reporting=\"PassedIncomplete\">\
         <course><ver>1</ver><duration /><url>http://www.servername.com/story/index_lms.html</url></course><lesson><title>{title}</title><id>course</id></lesson></lms></state>"
    )
}

/// A name, its value and what is under it, as the player's settings are written.
fn option(name: &str, value: &str, under: &str) -> String {
    format!("<option name=\"{name}\" value=\"{value}\"><options>{under}</options><properties /></option>")
}

pub fn player(g: &mut Guids, deck: &Deck) -> String {
    let title = esc(&deck.title);
    let on = |name: &str, v: bool| option(name, if v { "true" } else { "false" }, "");
    let tabs = [("resources", -1, "Resources", false, "linkright"), ("outline", 0, "Menu", true, "sidebar"), ("glossary", -1, "Glossary", false, "sidebar"), ("transcript", -1, "Notes", false, "sidebar")]
        .iter()
        .map(|(n, i, d, v, at)| format!("<listitem name=\"{n}\" index=\"{i}\" description=\"{d}\" value=\"{v}\" group=\"{at}\" />"))
        .collect::<String>();
    let sidebar = [
        option("title_enabled", "true", &option("title_text", &title, "")),
        on("logo_enabled", false),
        option("sidebar_enabled", "true", &(option("sidebarpos", "left", "") + &on("closed", false))),
        format!("<optionlist name=\"tabs\"><listitems>{tabs}</listitems></optionlist>"),
        on("time_enabled", false),
        on("video_enabled", false),
    ]
    .concat();
    let menu = [option("flow", "free", ""), on("wraplistitems", true), on("tooltips", true), on("autocollapse", false), on("autonumber", false), on("enableresultsicons", true)].concat();
    let controls = [on("volume", true), option("seekbar", "true", &on("readonly", false)), on("pauseplay", true), on("replay", true), on("search", false), on("closed_captions", false)].concat();
    let group = |name: &str, inner: &str| format!("<optiongroup name=\"{name}\"><options>{inner}</options></optiongroup>");
    let groups = [group("sidebaroptions", &sidebar), group("menuoptions", &menu), group("controls", &controls), group("bottombaroptions", &on("bottombar_enabled", true))].concat();
    format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><player xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" product=\"sl\" inheritedfrom=\"Default Player\" guid=\"{}\" name=\"Storyline Player\" \
         restrictbuttons=\"true\" fontname=\"Open Sans\" closedcaptionsfontname=\"Open Sans\" unifiedfontname=\"Lato\" unifiedclosedcaptionsfontname=\"Lato\" fontscale=\"100\" modified=\"true\" version=\"3\"><TimerFormat /><righttoleft>{}</righttoleft>\
         <control_options><valuetypes /><optiongroups>{groups}</optiongroups></control_options><IsUserDefinedTitle>false</IsUserDefinedTitle><ShowPresenter>false</ShowPresenter><showclosedcaptionscontrol>false</showclosedcaptionscontrol>\
         <searchboxinmenutab>false</searchboxinmenutab><showvolumecontrol>true</showvolumecontrol><showseekbar>true</showseekbar><chromeless>false</chromeless><MenuFlow>free</MenuFlow><NextButtonType>icon</NextButtonType>\
         <PreviousButtonType>icon</PreviousButtonType><SubmitButtonType>icon</SubmitButtonType><EnableResultsIcons>true</EnableResultsIcons><colorscheme name=\"Default\" theme=\"\"><frame_colors /></colorscheme>\
         <navigationsettings forcescroll=\"true\" answersubmission=\"OneAtATime\" allowfinishwithoutanswering=\"false\"><browsersettings browsersize=\"Current\" playersize=\"Locked\" responsivephoneorientation=\"LandscapeAndPortrait\" \
         responsivetabletorientation=\"LandscapeAndPortrait\" newwindow=\"false\" showcontrols=\"true\" allowresize=\"false\" /><resumesettings restartresume=\"Prompt\" ignorecookie=\"true\" /></navigationsettings>\
         <textlabels name=\"English\" language=\"\" code=\"en-US\"><Modified>false</Modified><IsMaster>true</IsMaster><strings /></textlabels><logo assetguid=\"{NONE}\" AssetName=\"\" /><resources description=\"\"><items /><BlockGuid>{}</BlockGuid></resources>\
         <glossary><terms /></glossary><links><items /></links></player>",
        g.next(),
        deck.rtl,
        g.next()
    )
}

/// What Storyline's start page shows of the file without opening it.
pub fn summary(g: &mut Guids, deck: &Deck, slides: &HashMap<Id, String>, scenes: &HashMap<&Id, String>, thumbs: &[(String, Vec<u8>)]) -> String {
    let count = deck.slides().count();
    let mut s = format!(
        "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?><summary xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\">\
         <publish slidecount=\"{count}\" additionalstepcount=\"-1\" navigationcount=\"{count}\" startobjectpath=\"\" requiresplayertopbar=\"true\" requiresplayerbottombar=\"true\" /><scenes>"
    );
    let mut thumbs = thumbs.iter();
    for scene in &deck.scenes {
        s.push_str(&format!("<scene name=\"{}\" g=\"{}\"><slides>", esc(&scene.name), scenes[&scene.id]));
        for x in &scene.slides {
            let picture = thumbs.next().map(|(_, b)| base64::engine::general_purpose::STANDARD.encode(b)).unwrap_or_default();
            s.push_str(&format!("<slide name=\"{}\" g=\"{}\" verG=\"{}\" note=\"{}\" thumbnail=\"{picture}\" />", esc(&x.name), slides[&x.id], g.next(), esc(&words::plain(&x.notes))));
        }
        s.push_str("</slides></scene>");
    }
    s.push_str("</scenes></summary>");
    s
}

/// A small picture in the slide's colour: Storyline draws a real one when it opens the slide.
pub fn thumbnail(c: Rgba) -> Vec<u8> {
    let pic = image::RgbImage::from_pixel(300, 169, image::Rgb(c.rgb));
    let mut out = Vec::new();
    // Writing to memory can't fail.
    let _ = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut Cursor::new(&mut out), 80).encode_image(&pic);
    out
}
