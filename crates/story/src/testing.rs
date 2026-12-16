//! A small synthetic `.story`, built in code, for tests. It follows the shape
//! of a real file (the same element and attribute names) but holds invented
//! content.

use crate::archive::testing::zip_of;

pub const VTT: &str = "WEBVTT\n\n00:00:00.000 --> 00:00:01.500\nHello there.\n\n00:00:01.500 --> 00:00:03.000\nWelcome aboard.\n";
pub const PIC: &[u8] = b"\x89PNG-pic";
pub const AUDIO: &[u8] = b"ID3-audio";

fn story_xml() -> String {
    format!(
        r#"<story>
  <varLst>
    <var g="v-builtin" name="Player.ZoomToFit" dataType="bool" val="false" type="builtIn"/>
    <var g="v-score" name="Score" dataType="num" val="2" type="user"/>
    <var g="v-name" name="Learner" dataType="text" val="Ann" type="user"/>
    <var g="v-seen" name="Seen" dataType="bool" val="true" type="user"/>
  </varLst>
  <mediaLst><mediaLst>
    <media g="m-pic" type="Png" displayName="logo.png" bytes="{pic}"/>
    <audio g="m-aud" type="Mp3" displayName="Hello there" bytes="{aud}">
      <aiAudioTts text="Hello there.&#13;&#10;Welcome aboard." voiceId="voice123"/>
    </audio>
    <media g="m-vtt" type="Vtt" displayName="" bytes="{vtt}"/>
    <media g="m-lost" type="Png" displayName="lost.png" bytes="99999"/>
  </mediaLst></mediaLst>
  <sceneLst>
    <scene g="sc1" name="Introduction"><sldIdLst><sldId>R1</sldId><sldId>R2</sldId></sldIdLst></scene>
    <scene g="sc2" name="Check"><sldIdLst><sldId>R3</sldId><sldId>R4</sldId></sldIdLst></scene>
  </sceneLst>
  <propLst><prop id="15"><sz w="960" h="540"/></prop></propLst>
  <defaultVoice id="Joanna" langCode="en-US" voiceName="Joanna"/>
  <quizMgr><quizLst><quiz passScore="70"/></quizLst></quizMgr>
</story>"#,
        pic = PIC.len(),
        aud = AUDIO.len(),
        vtt = VTT.len()
    )
}

const RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Type="slide" Target="/story/slides/slide.xml" Id="R1"/>
  <Relationship Type="slide" Target="/story/slides/slide2.xml" Id="R2"/>
  <Relationship Type="slide" Target="/story/slides/slide3.xml" Id="R3"/>
  <Relationship Type="slide" Target="/story/slides/slide4.xml" Id="R4"/>
</Relationships>"#;

/// Wrap objects in a slide.
fn slide(g: &str, name: &str, len: u32, body: &str, layers: &str, triggers: &str) -> String {
    format!(
        r#"<sld g="{g}" name="{name}" advMode="user" resetMode="y" layoutG="lay1">
  <tmProps min="{len}"/>
  <weirdThing future="yes"><nested/></weirdThing>
  <shapeLst>{body}</shapeLst>
  <sldLayerLst>{layers}</sldLayerLst>
  <trigLst>{triggers}</trigLst>
  <note>&lt;Document&gt;&lt;Content&gt;&lt;Block&gt;&lt;Span Text="Speaker notes here."/&gt;&lt;/Block&gt;&lt;/Content&gt;&lt;/Document&gt;</note>
</sld>"#
    )
}

fn text_doc(spans: &str) -> String {
    let doc = format!("<Document><Content><Block><Style Justification=\"Center\"/>{spans}</Block></Content></Document>");
    doc.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn text_box(g: &str, [l, t, r, b]: [u32; 4], spans: &str, plain: &str) -> String {
    format!(
        r#"<textBox g="{g}" name="Text Box" horzAlign="l" vertAlign="m">
  <tmCtxLst><txtTmCtx start="500" dur="3000" untilEnd="true"/></tmCtxLst>
  <trigLst/><stateLst/>
  <bG><noFill/><noLine/></bG>
  <loc l="{l}" t="{t}" r="{r}" b="{b}"/>
  <animEffect><entr><fade dur="PT0.75S" easingType="lin"/></entr></animEffect>
  <text>{}</text><plain>{plain}</plain>
</textBox>"#,
        text_doc(spans)
    )
}

fn slide_one() -> String {
    let title = text_box(
        "t-title",
        [100, 50, 500, 110],
        r##"<Span Text="Big " ><Style FontFamily="Montserrat" FontSize="24" FontIsBold="True" ForegroundColor="#112233"/></Span><Span Text="bold"><Style FontFamily="Montserrat" FontSize="24" FontIsBold="True" ForegroundColor="#112233"/></Span>"##,
        "Big bold",
    );
    let pic = r#"<pic g="p1" name="Logo" assetG="m-pic" rot="90">
  <tmCtxLst><tmCtx start="0" dur="0" untilEnd="true"/></tmCtxLst>
  <trigLst/><stateLst/><loc l="20" t="460" r="175" b="512"/><alt>The logo</alt>
</pic>"#;
    let sound = r#"<aisound g="a1" name="AI Text-to-Speech" assetG="m-aud">
  <tmCtxLst><sndTmCtx start="1000" dur="3000" untilEnd="false"/></tmCtxLst>
  <trigLst/><stateLst/><loc l="-38" t="511" r="-8" b="540"/><sndProps volume="50" ccG="m-vtt"/>
</aisound>"#;
    let bg = r#"<bG><solidFill><clr><srgbClr val="29B494"/></clr></solidFill><solidLine><clr><srgbClr val="000000"/></clr></solidLine><lineStyle w="2"/></bG>"#;
    let button = format!(
        r#"<btn g="b1" name="Button" initState="Normal">
  <tmCtxLst><txtTmCtx start="2000" dur="2000" untilEnd="true"/></tmCtxLst>
  <trigLst>
    <trig g="tg1"><data enabled="true" event="OnClick" action="showSubSlide" actSubType="spec"><sldLayer showG="l1"/></data><condLst/></trig>
    <trig g="tg2"><data enabled="true" event="OnClick" action="jumpToSlide" actSubType="spec"><slide jumpG="s2"/></data><condLst/></trig>
    <trig g="tg3"><data enabled="true" event="OnClick" action="adjustVar" actSubType="next"><other varG="v-score" op="add" dblVal="1"/></data><condLst/></trig>
    <trig g="tg4"><data enabled="true" event="OnEntersSlide" action="changeShapeState" actSubType="next"><shape setStateName="Disabled" setstateop="ass"><stateLst/></shape></data><condLst/></trig>
    <trig g="tg5"><data enabled="true" event="OnClick" action="jumpToFileUrl" actSubType="next"><other open="https://example.com/more"/></data><condLst/></trig>
  </trigLst>
  <stateLst>
    <state name="Normal"><shapeLst><btn>{bg}<text/><plain>Start</plain></btn></shapeLst></state>
    <state name="Hover"><shapeLst><btn><bG><solidFill><clr><srgbClr val="FF0000"/></clr></solidFill></bG><text/><plain>Start now</plain></btn></shapeLst></state>
    <state name="Disabled"><shapeLst><btn>{bg}<text/><plain>Start</plain></btn></shapeLst></state>
  </stateLst>
  {bg}
  <loc l="400" t="300" r="560" b="340"/>
  <text/><plain>Start</plain>
</btn>"#
    );
    let rect = r#"<roundRect g="r1" name="Panel"><tmCtxLst><tmCtx start="0" dur="2500" untilEnd="false"/></tmCtxLst><trigLst/><stateLst/>
  <bG><solidFill><clr><schemeClr val="accent1"/><alpha val="50000"/></clr></solidFill><noLine/></bG><loc l="10" t="10" r="110" b="60"/>
  <animEffect><entr><fly dir="b" dur="PT1S"/></entr><exit><fade dur="PT0.5S"/></exit></animEffect></roundRect>"#;
    let group = r#"<group g="grp" name="Group"><tmCtxLst><tmCtx start="0" dur="0" untilEnd="true"/></tmCtxLst><trigLst/><stateLst/><loc l="600" t="100" r="800" b="200"/><childLst><g>c1</g></childLst></group>
<textBox g="c1" parentG="grp" name="Inside"><tmCtxLst><txtTmCtx start="0" dur="0" untilEnd="true"/></tmCtxLst><trigLst/><stateLst/><bG><noFill/></bG><loc l="610" t="110" r="700" b="130"/><text/><plain>In a group</plain></textBox>"#;
    let unknown = r#"<mysteryShape g="x1" name="Mystery"><loc l="1" t="1" r="9" b="9"/></mysteryShape>
<importedVector g="iv" name="Freeform"><loc l="1" t="1" r="9" b="9"/></importedVector>"#;
    let body = [title, pic.to_owned(), sound.to_owned(), button, rect.to_owned(), group.to_owned(), unknown.to_owned()].concat();

    let layer = format!(
        r#"<sldLayer g="l1" name="Popup" modal="true" pause="true" hideEnd="false" resetMode="n">
  <tmProps min="3000" visible="false"/>
  <shapeLst>
    {}
    <group g="lg" name="Close group"><tmCtxLst><tmCtx start="0" dur="0" untilEnd="true"/></tmCtxLst>
      <trigLst><trig g="tg6"><data enabled="true" event="OnClick" action="hideSubSlide" actSubType="me"><sldLayer/></data><condLst/></trig></trigLst>
      <stateLst/><loc l="300" t="300" r="400" b="340"/></group>
    <rect g="lr" parentG="lg" name="Close"><tmCtxLst><tmCtx start="0" dur="0" untilEnd="true"/></tmCtxLst><trigLst/><stateLst/><bG><solidFill><clr><srgbClr val="FFFFFF"/></clr></solidFill></bG><loc l="300" t="300" r="400" b="340"/></rect>
  </shapeLst>
  <trigLst/>
</sldLayer>"#,
        text_box("t-pop", [50, 50, 300, 100], r#"<Span Text="Popup text"/>"#, "Popup text")
    );
    let slide_trigs = r#"<trig g="st1"><data enabled="true" event="OnStart" action="adjustVar"><other varG="v-name" op="ass" varVal1="Bob"/></data><condLst/></trig>
<trig g="st2"><data enabled="true" event="OnNextButtonClick" action="jumpToSlide" actSubType="next"><slide/></data><condLst/></trig>
<trig g="st3"><data enabled="true" event="OnNextButtonClick" action="jumpToSlide" actSubType="spec"><slide jumpG="s3"/></data><condLst/></trig>"#;
    slide("s1", "Welcome", 5000, &body, &layer, slide_trigs)
}

fn slide_two() -> String {
    slide("s2", "Second", 2000, &text_box("t2", [10, 10, 200, 40], r#"<Span Text="Second slide"/>"#, "Second slide"), "", "")
}

fn slide_three() -> String {
    let radio = |g: &str, t: u32, label: &str, correct: bool| {
        format!(
            r#"<radio g="{g}" name="Radio Button"><loc l="20" t="{t}" r="900" b="{b}"/><stateLst><state name="Normal"><shapeLst><radio><plain>{label}</plain></radio></shapeLst></state></stateLst><scoreData correct="{correct}" pts="0"/></radio>"#,
            b = t + 40
        )
    };
    let body = [
        r#"<multiChoiceIntr g="q" name="Question Choice"><loc l="20" t="200" r="900" b="400"/><intrProps corPts="10" attempts="1" corFbG="fb1" incFbG="fb2"/></multiChoiceIntr>"#.to_owned(),
        r#"<textBox g="qt" name="Question Title"><ph type="title"/><loc l="30" t="100" r="900" b="190"/><plain>Pick the right one</plain></textBox>"#.to_owned(),
        radio("c1", 200, "Wrong", false),
        radio("c2", 250, "Right", true),
        r#"<btn g="sub"><loc l="20" t="470" r="170" b="510"/><trigLst><trig><data event="OnClick" action="submitInteraction"/><condLst/></trig></trigLst><plain>Submit</plain></btn>"#.to_owned(),
    ]
    .concat();
    let layers = r#"<feedBackLayer g="fb1"><shapeLst><aisound assetG="m-aud"/></shapeLst></feedBackLayer><feedBackLayer g="fb2" name="" defaultName="Incorrect"><shapeLst><textBox g="fbt" name="Told"><loc l="100" t="100" r="500" b="200"/><plain>Have another look</plain></textBox></shapeLst><trigLst><trig g="fbx"><data enabled="true" event="OnClick" action="hideSubSlide" actSubType="me"><sldLayer/></data><condLst/></trig></trigLst></feedBackLayer>"#;
    slide("s3", "Question 1", 3000, &body, layers, "")
}

fn slide_four() -> String {
    let body = r#"<rsltsIntr g="res"><loc l="0" t="0" r="960" b="540"/></rsltsIntr>"#;
    let trigs = r#"<trig><data enabled="true" event="OnStart" action="SubmitQuizSL"/><condLst/></trig>"#;
    slide("s4", "Results", 2000, body, "", trigs)
}

fn player_props() -> &'static str {
    r#"<player>
  <showvolumecontrol>false</showvolumecontrol>
  <ShowSeekBar>true</ShowSeekBar>
  <menu><listitem name="resources" value="true"/><listitem name="glossary" value="false"/></menu>
  <resources description="Links">
    <items>
      <item guid="a" url="https://example.com/docs" title="Docs"/>
      <item guid="b" url="http://example.com/insecure" title="Insecure"/>
    </items>
  </resources>
  <glossary><terms><term name="Term" definition="What it means."/></terms></glossary>
</player>"#
}

const LAYOUT: &str = r#"<layout g="lay-g" internalG="lay1"><bg><solidFill><clr><srgbClr val="000132"/></clr></solidFill></bg></layout>"#;

const CORE_RELS: &str = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Type="main" Target="/story/story.xml" Id="a"/>
  <Relationship Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="/package/services/metadata/core-properties/x.psmdcp" Id="b"/>
</Relationships>"#;

const CORE: &str = r#"<coreProperties xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/" xmlns="http://schemas.openxmlformats.org/package/2006/metadata/core-properties">
  <dcterms:created>2021-09-08T16:43:00.3533488Z</dcterms:created><dc:creator>Pat Author</dc:creator>
  <dcterms:modified>2026-02-11T17:57:01Z</dcterms:modified><dc:title>Safety Basics</dc:title>
</coreProperties>"#;

/// The files of the synthetic story, as `(path, bytes)`.
pub fn files() -> Vec<(String, Vec<u8>)> {
    let mut out: Vec<(String, Vec<u8>)> = vec![
        ("story/story.xml".into(), story_xml().into_bytes()),
        ("story/_rels/story.xml.rels".into(), RELS.as_bytes().to_vec()),
        ("story/slides/slide.xml".into(), slide_one().into_bytes()),
        ("story/slides/slide2.xml".into(), slide_two().into_bytes()),
        ("story/slides/slide3.xml".into(), slide_three().into_bytes()),
        ("story/slides/slide4.xml".into(), slide_four().into_bytes()),
        ("story/playerProps.xml".into(), player_props().as_bytes().to_vec()),
        ("story/slideLayouts/slideLayout.xml".into(), LAYOUT.as_bytes().to_vec()),
        ("story/slideMasters/slideMaster.xml".into(), b"<master/>".to_vec()),
        ("_rels/.rels".into(), CORE_RELS.as_bytes().to_vec()),
        ("package/services/metadata/core-properties/x.psmdcp".into(), CORE.as_bytes().to_vec()),
        ("story/media/RpicPicPicPic.png".into(), PIC.to_vec()),
        ("story/media/RaudAudAudAud.mp3".into(), AUDIO.to_vec()),
        ("story/media/RvttVttVttVtt.vtt".into(), VTT.as_bytes().to_vec()),
    ];
    out.sort();
    out
}

/// The synthetic story as a zip.
pub fn story_zip() -> Vec<u8> {
    zip_of_owned(&files())
}

pub fn zip_of_owned(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let refs: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
    zip_of(&refs)
}
