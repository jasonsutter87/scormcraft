//! Skill cards: a lesson of a few minutes, sized for a phone-shaped window in
//! an app. A hook, a few cards to read, and a short quiz that explains each
//! answer. The lesson is written as JSON (docs/skill-cards.md) and becomes an
//! ordinary course, to change like any other.

use scormcraft_core::schema::{Course, CourseError};
use scormcraft_core::{Id, LocaleKey};
use serde::Deserialize;
use serde_json::{json, Value};

/// The stage: a phone held upright.
pub const WIDTH: u32 = 400;
pub const HEIGHT: u32 = 720;
const MARGIN: u32 = 28;

const MOST_CARDS: usize = 50;
const MOST_ANSWERS: usize = 8;
const LONGEST: usize = 2000;

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Lesson {
    pub title: String,
    #[serde(default = "english")]
    pub language: String,
    pub hook: Card,
    pub cards: Vec<Card>,
    #[serde(default)]
    pub quiz: Vec<Question>,
    /// Percent of the points that pass the quiz.
    #[serde(default = "most")]
    pub passing_score: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
    /// An emoji or a few letters, shown large.
    #[serde(default)]
    pub mark: String,
    pub title: String,
    #[serde(default)]
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    pub question: String,
    /// The answers to choose from. Left out for true or false.
    #[serde(default)]
    pub options: Vec<String>,
    pub answer: Answer,
    /// Told after answering, right or wrong.
    #[serde(default)]
    pub explanation: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum Answer {
    TrueFalse(bool),
    /// The option's place, from 0.
    Place(usize),
    /// The option's own words.
    Words(String),
}

fn english() -> String {
    "en".into()
}

fn most() -> u32 {
    70
}

/// Whether some JSON is meant as a lesson and not a course.
pub fn is_lesson(v: &Value) -> bool {
    v.get("scenes").is_none() && v.get("cards").is_some_and(Value::is_array)
}

/// The course for a lesson. The error says what to change, in words for the
/// person who wrote the lesson.
pub fn course(lesson: Value) -> Result<Course, String> {
    let lesson: Lesson = serde_json::from_value(lesson).map_err(|e| format!("this lesson can't be read: {e}"))?;
    lesson.check()?;
    lesson.build().map_err(|e| format!("this lesson doesn't make a course: {e}"))
}

impl Question {
    /// The right option's place, or what is wrong.
    fn right(&self) -> Result<usize, &'static str> {
        match &self.answer {
            Answer::TrueFalse(_) if !self.options.is_empty() => Err("the answer must be one of its options, not true or false"),
            Answer::TrueFalse(b) => Ok(usize::from(!b)),
            _ if self.options.len() < 2 => Err("give it two or more options, or make the answer true or false"),
            Answer::Place(i) if *i < self.options.len() => Ok(*i),
            Answer::Place(_) => Err("the answer is past the last option (the first is 0)"),
            Answer::Words(w) => self.options.iter().position(|o| o.trim() == w.trim()).ok_or("the answer isn't one of its options"),
        }
    }
}

impl Lesson {
    fn check(&self) -> Result<(), String> {
        let text = |what: &str, s: &str, needed: bool| {
            if needed && s.trim().is_empty() {
                return Err(format!("{what} is empty"));
            }
            if s.chars().count() > LONGEST {
                return Err(format!("{what} is over {LONGEST} characters"));
            }
            Ok(())
        };
        text("the title", &self.title, true)?;
        if LocaleKey::try_from(self.language.clone()).is_err() {
            return Err("the language isn't one, such as en or pt-BR".into());
        }
        if self.passing_score > 100 {
            return Err("the passing score is a percentage, 0 to 100".into());
        }
        if self.cards.is_empty() || self.cards.len() > MOST_CARDS || self.quiz.len() > MOST_CARDS {
            return Err(format!("a lesson has 1 to {MOST_CARDS} cards and at most {MOST_CARDS} questions"));
        }
        let hook = std::iter::once(("the hook".to_owned(), &self.hook));
        for (name, c) in hook.chain(self.cards.iter().enumerate().map(|(i, c)| (format!("card {}", i + 1), c))) {
            text(&format!("the title of {name}"), &c.title, true)?;
            text(&format!("the text of {name}"), &c.text, false)?;
            if c.mark.chars().count() > 12 {
                return Err(format!("the mark of {name} is more than an emoji or a few letters"));
            }
        }
        for (i, q) in self.quiz.iter().enumerate() {
            let name = format!("question {}", i + 1);
            text(&name, &q.question, true)?;
            text(&format!("the explanation of {name}"), &q.explanation, false)?;
            if q.options.len() > MOST_ANSWERS {
                return Err(format!("{name} has more than {MOST_ANSWERS} options"));
            }
            for o in &q.options {
                text(&format!("an option of {name}"), o, true)?;
            }
            q.right().map_err(|e| format!("{name}: {e}"))?;
        }
        Ok(())
    }

    fn build(&self) -> Result<Course, CourseError> {
        let l = &self.language;
        let mut slides = vec![self.hook_slide()];
        let count = self.cards.len();
        slides.extend(self.cards.iter().enumerate().map(|(i, c)| self.card_slide(c, i + 1, count)));
        slides.extend(self.quiz.iter().enumerate().map(|(i, q)| self.quiz_slide(q, i + 1)));
        let mut course = json!({
            "schemaVersion": "1.0.0",
            "id": Id::new().to_string(),
            "metadata": { "title": { l: self.title.trim() }, "language": l, "supportedLocales": [l] },
            "stageSize": { "width": WIDTH, "height": HEIGHT },
            "navigation": { "mode": "linear", "showMenu": false, "showProgress": true, "allowBack": true, "allowSkip": false },
            "completion": { "courseRules": [{ "type": "allSlides" }], "logicOperator": "all" },
            "scenes": [{ "id": Id::new().to_string(), "name": self.title.trim(), "slides": slides }],
        });
        if self.quiz.is_empty() {
            course["scoring"] = json!({ "mode": "knowledge-check" });
        } else {
            course["scoring"] = json!({ "mode": "graded", "passingScore": self.passing_score, "maxAttempts": 1, "showResults": true, "trackInteractions": true });
            let results = json!({
                "id": Id::new().to_string(), "name": "Results", "type": "results", "background": { "color": "var(--pd-background)" }, "blocks": [],
                "showScore": true, "showPassFail": true, "passingScore": self.passing_score, "retryAllowed": true, "maxRetries": 5,
            });
            if let Some(s) = course["scenes"][0]["slides"].as_array_mut() {
                s.push(results);
            }
        }
        Course::from_value(course)
    }

    /// The whole of a card, its parts one under the other. On the slide it
    /// fills the stage; its parts keep to the margins.
    fn page(&self, fill: &str, parts: Vec<Value>) -> Value {
        json!({
            "id": Id::new().to_string(), "type": "container", "layout": "column", "name": "Page",
            "position": { "x": 0, "y": 0 }, "size": { "width": WIDTH, "height": HEIGHT },
            "paddingSides": { "top": 72, "right": MARGIN, "bottom": 40, "left": MARGIN }, "gap": 18,
            "background": { "kind": "solid", "color": fill },
            "children": parts,
        })
    }

    fn text(&self, name: &str, words: &str, size: u32, weight: &str, color: &str) -> Value {
        let heading = matches!(name, "Title");
        json!({
            "id": Id::new().to_string(), "type": "text", "name": name, "content": { self.language.as_str(): words.trim() },
            "position": { "x": MARGIN, "y": 72 }, "size": { "width": WIDTH - 2 * MARGIN, "height": size * 2 },
            "flow": { "width": "fill", "height": "hug" },
            "style": {
                "fontFamily": if heading { "var(--pd-font-heading)" } else { "var(--pd-font-body)" },
                "fontSize": size, "fontWeight": weight, "color": color, "textAlign": "left", "verticalAlign": "top",
                "lineHeight": if heading { 1.15 } else { 1.5 }, "letterSpacing": 0,
            },
        })
    }

    fn slide(name: &str, fill: &str, page: Value) -> Value {
        json!({ "id": Id::new().to_string(), "name": name, "type": "content", "background": { "color": fill }, "transition": { "type": "slide-left", "duration": 300 }, "blocks": [page] })
    }

    fn hook_slide(&self) -> Value {
        let fill = "var(--pd-primary)";
        let mut parts = Vec::new();
        if !self.hook.mark.trim().is_empty() {
            parts.push(self.text("Mark", &self.hook.mark, 72, "400", "var(--pd-surface)"));
        }
        parts.push(self.text("Title", &self.hook.title, 38, "800", "var(--pd-surface)"));
        if !self.hook.text.trim().is_empty() {
            parts.push(self.text("Text", &self.hook.text, 19, "400", "var(--pd-surface)"));
        }
        Self::slide("Hook", fill, self.page(fill, parts))
    }

    fn card_slide(&self, c: &Card, n: usize, of: usize) -> Value {
        let fill = "var(--pd-surface)";
        let mut parts = vec![self.text("Count", &format!("{n} / {of}"), 14, "700", "var(--pd-primary)")];
        if !c.mark.trim().is_empty() {
            parts.push(self.text("Mark", &c.mark, 56, "400", "var(--pd-primary)"));
        }
        parts.push(self.text("Title", &c.title, 30, "800", "var(--pd-text)"));
        if !c.text.trim().is_empty() {
            parts.push(self.text("Text", &c.text, 18, "400", "var(--pd-text)"));
        }
        Self::slide(&format!("Card {n}"), fill, self.page(fill, parts))
    }

    fn quiz_slide(&self, q: &Question, n: usize) -> Value {
        let l = self.language.as_str();
        let right = q.right().unwrap_or(0);
        let mut question = json!({ "id": Id::new().to_string(), "prompt": { l: q.question.trim() }, "points": 10 });
        if q.options.is_empty() {
            question["type"] = "true-false".into();
            question["correctAnswer"] = (right == 0).into();
        } else {
            question["type"] = "multiple-choice".into();
            question["allowMultiple"] = false.into();
            question["choices"] = q.options.iter().enumerate().map(|(i, o)| json!({ "id": Id::new().to_string(), "text": { l: o.trim() }, "correct": i == right })).collect();
        }
        if !q.explanation.trim().is_empty() {
            question["feedback"] = json!({ "correct": { l: q.explanation.trim() }, "incorrect": { l: q.explanation.trim() } });
        }
        json!({
            "id": Id::new().to_string(), "name": format!("Question {n}"), "type": "quiz", "background": { "color": "var(--pd-background)" },
            "blocks": [], "question": question, "completionRule": { "type": "allInteractions" }, "navigation": { "allowBack": false },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson() -> Value {
        json!({
            "title": "Strong passwords",
            "hook": { "mark": "🔑", "title": "Is yours on the list?", "text": "Most stolen passwords are guessed in under a second." },
            "cards": [{ "title": "Long beats clever" }, { "mark": "2", "title": "One for each place", "text": "So that one leak stays one leak." }],
            "quiz": [
                { "question": "A long phrase is safer than a short jumble.", "answer": true, "explanation": "Length counts most." },
                { "question": "Where do you keep them?", "options": ["On a note", "In a password manager"], "answer": "In a password manager" },
                { "question": "How many places may share one?", "options": ["None", "Two"], "answer": 0 },
            ],
        })
    }

    #[test]
    fn a_lesson_becomes_a_course() {
        assert!(is_lesson(&lesson()));
        let c = course(lesson()).unwrap();
        let v = serde_json::to_value(&c).unwrap();
        assert!(!is_lesson(&v));
        let slides = v["scenes"][0]["slides"].as_array().unwrap();
        assert_eq!(slides.iter().map(|s| s["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Hook", "Card 1", "Card 2", "Question 1", "Question 2", "Question 3", "Results"]);
        assert_eq!(slides[3]["question"]["correctAnswer"], true);
        assert_eq!(slides[3]["question"]["feedback"]["incorrect"]["en"], "Length counts most.");
        let right = |i: usize| slides[i]["question"]["choices"].as_array().unwrap().iter().position(|c| c["correct"] == true);
        assert_eq!((right(4), right(5)), (Some(1), Some(0)));
        assert_eq!((v["stageSize"]["width"].as_u64(), v["scoring"]["passingScore"].as_f64()), (Some(400), Some(70.0)));
    }

    #[test]
    fn a_lesson_without_a_quiz_has_no_score() {
        let mut l = lesson();
        l.as_object_mut().unwrap().remove("quiz");
        let v = serde_json::to_value(course(l).unwrap()).unwrap();
        assert_eq!(v["scenes"][0]["slides"].as_array().unwrap().len(), 3);
        assert_eq!(v["scoring"]["mode"], "knowledge-check");
    }

    #[test]
    fn what_is_wrong_is_said_plainly() {
        let wrong = |change: fn(&mut Value)| {
            let mut l = lesson();
            change(&mut l);
            course(l).unwrap_err()
        };
        assert_eq!(wrong(|l| l["quiz"][1]["answer"] = "Nowhere".into()), "question 2: the answer isn't one of its options");
        assert_eq!(wrong(|l| l["quiz"][2]["answer"] = 2.into()), "question 3: the answer is past the last option (the first is 0)");
        assert_eq!(wrong(|l| l["quiz"][0]["answer"] = 1.into()), "question 1: give it two or more options, or make the answer true or false");
        assert_eq!(wrong(|l| l["cards"][1]["title"] = " ".into()), "the title of card 2 is empty");
        assert_eq!(wrong(|l| l["language"] = "!!".into()), "the language isn't one, such as en or pt-BR");
        assert!(wrong(|l| l["cards"] = json!([])).starts_with("a lesson has 1 to"));
        assert!(wrong(|l| l["cards"][0]["titel"] = "x".into()).contains("titel"));
    }
}
