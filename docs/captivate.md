# Taking a course to Adobe Captivate

Adobe doesn't publish the format of Captivate projects, neither the `.cptx` of
Captivate Classic nor the `.cpt` of the new Captivate, and we know of no other
tool that writes them. So SCORMCraft makes no Captivate project. What
Captivate does take is PowerPoint, and SCORMCraft makes that:

1. In SCORMCraft: **File › Export › PowerPoint or Adobe Captivate (.pptx)**.
2. In Captivate, make a new project from that PowerPoint file.

What we know of the result is from Adobe's own words, [on Captivate
13](https://elearning.adobe.com/2025/12/import-powerpoint-in-adobe-captivate-13).
We have not opened one of our files in Captivate yet: if you do, please tell us
how it went in [#362](https://github.com/jasonsutter87/scormcraft/issues/362).

- Text, shapes and pictures can be edited, and animations go on the timeline.
- Tables come in as pictures.
- Slides keep their size. The project is for desktop screens, not responsive.
- Speaker notes don't come in as notes.
- Versions of the new Captivate before 13 may not import PowerPoint.

What the PowerPoint export itself leaves out is lost on this way too:
questions become plain text, layers become hidden slides, and variables,
scripts and most triggers are gone. Build the questions again in Captivate.

To only *play* the course beside Captivate courses, export it for your LMS
(SCORM, xAPI or cmi5) instead: nothing is lost.
