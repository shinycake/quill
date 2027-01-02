//! Dictated words against a field the person goes on using. Each test is one
//! rule that could break.
use super::*;

fn part<'a>(text: &'a str, range: &std::ops::Range<usize>) -> &'a str {
    text.get(range.clone()).expect("whole characters")
}

/// A message field with a caret, without a window.
struct Field {
    text: String,
    selection: Range<usize>,
    words: FieldWords,
    unsettled: Vec<String>,
}

fn words(text: &str) -> Vec<Word> {
    text.split(' ')
        .filter(|word| !word.is_empty())
        .map(|word| Word::new(word, false))
        .collect()
}

impl Field {
    /// `|` is the caret; two of them hold the selection.
    fn new(marked: &str) -> Self {
        let mut marks = marked.match_indices('|').map(|(at, _)| at);
        let start = marks.next().expect("a caret");
        let end = marks.next().map_or(start, |end| end - 1);
        let mut words = FieldWords::default();
        words.set_language("en");
        Self {
            text: marked.replace('|', ""),
            selection: start..end,
            words,
            unsettled: Vec::new(),
        }
    }

    fn marked(&self) -> String {
        let mut text = self.text.clone();
        if !self.selection.is_empty() {
            text.insert(self.selection.end, '|');
        }
        text.insert(self.selection.start, '|');
        text
    }

    fn write(&mut self, list: Vec<Word>, settled: usize) -> &mut Self {
        let writing = self
            .words
            .hear(&list, settled, &self.text, self.selection.clone());
        for (range, text) in &writing.edits {
            self.text.replace_range(range.clone(), text);
        }
        assert_eq!(self.text, writing.text, "the edits make the text");
        self.selection = writing.selection;
        self.unsettled = writing
            .unsettled
            .iter()
            .map(|range| part(&self.text, range).trim().to_owned())
            .collect();
        self
    }

    /// Words that may still change.
    fn hear(&mut self, text: &str) -> &mut Self {
        self.write(words(text), 0)
    }

    fn settle(&mut self, text: &str) -> &mut Self {
        let list = words(text);
        let settled = list.len();
        self.write(list, settled)
    }

    fn change(&mut self, range: Range<usize>, with: &str) -> &mut Self {
        let old = self.text.clone();
        self.text.replace_range(range.clone(), with);
        self.selection = range.start + with.len()..range.start + with.len();
        self.words.typed(&old, &self.text, self.selection.end);
        self
    }

    fn type_in(&mut self, text: &str) -> &mut Self {
        self.change(self.selection.clone(), text)
    }

    fn find(&self, text: &str) -> Range<usize> {
        let start = self.text.find(text).expect("it is there");
        start..start + text.len()
    }

    fn click(&mut self, at: usize) -> &mut Self {
        self.selection = at..at;
        self.words.caret_moved();
        self
    }
}

#[test]
fn words_go_to_the_caret_with_the_spaces_they_need() {
    for (field, heard, want) in [
        ("|", "Hello there", "Hello there|"),
        ("Well,|", "hello", "Well, hello|"),
        ("Well, |", "hello", "Well, hello|"),
        ("one |two", "more", "one more| two"),
        ("one| two", "more", "one more| two"),
        ("|, two", "one", "one|, two"),
        ("(|)", "aside", "(aside|)"),
        ("he said \"|", "hello", "he said \"hello|"),
        ("line\n|", "next", "line\nnext|"),
        ("你好|", "hello", "你好hello|"),
    ] {
        let mut it = Field::new(field);
        it.hear(heard);
        assert_eq!(it.marked(), want, "{field}");
    }
}

#[test]
fn words_of_a_script_without_spaces_get_none() {
    let mut it = Field::new("你|");
    let list = vec![Word::new("好", false), Word::new("吗", true)];
    it.write(list, 0);
    assert_eq!(it.marked(), "你好吗|");
}

#[test]
fn a_selection_is_replaced_by_the_first_words_and_not_before() {
    let mut it = Field::new("I am |very late| today");
    it.hear("");
    assert_eq!(it.marked(), "I am |very late| today", "nothing heard");
    it.hear("almost");
    assert_eq!(it.marked(), "I am almost| today");
    it.hear("almost there");
    assert_eq!(it.marked(), "I am almost there| today");
}

#[test]
fn corrections_change_the_words_where_they_stand() {
    let mut it = Field::new("|");
    it.hear("I scream")
        .hear("Ice cream is")
        .settle("Ice cream is cold.");
    assert_eq!(it.marked(), "Ice cream is cold.|");
    assert!(it.unsettled.is_empty());
    it.write(words("Ice cream is cold. Please bring"), 4);
    assert_eq!(it.unsettled, ["Please", "bring"]);
}

#[test]
fn what_a_hand_changed_no_correction_touches() {
    let mut it = Field::new("|");
    it.hear("meet jon at noon");
    let jon = it.find("jon");
    it.change(jon, "John");
    it.settle("Meet Joan at noon.");
    assert_eq!(it.text, "Meet John at noon.");
    // A word the person deleted does not come back either.
    let at = it.find(" at");
    it.change(at, "");
    it.settle("Meet Joan at noon!");
    assert_eq!(it.text, "Meet John noon!");
}

#[test]
fn typing_while_speaking_stays_and_the_next_words_follow_it() {
    let mut it = Field::new("|");
    it.hear("hello there").type_in(", my");
    assert_eq!(it.marked(), "hello there, my|");
    it.hear("Hello there friend");
    assert_eq!(it.marked(), "Hello there, my friend|");
    it.settle("Hello, there friend of");
    assert_eq!(it.marked(), "Hello, there, my friend of|");
}

#[test]
fn a_click_sends_the_next_words_there_and_corrections_stay_behind() {
    let mut it = Field::new("Dear Ann. Thanks.|");
    it.hear("see you");
    let at = it.find("Thanks").start;
    it.click(at).hear("see you soon");
    assert_eq!(it.marked(), "Dear Ann. soon| Thanks. see you");
    it.settle("See you soon");
    assert_eq!(it.marked(), "Dear Ann. soon| Thanks. See you");
}

#[test]
fn a_new_selection_is_replaced_by_the_next_words() {
    let mut it = Field::new("red car|");
    it.hear("drives fast");
    it.selection = it.find("red");
    it.words.caret_moved();
    it.hear("drives fast blue");
    assert_eq!(it.marked(), "blue| car drives fast");
}

#[test]
fn capitals_and_the_full_stop_give_way_only_where_it_is_certain() {
    for (field, heard, want) in [
        ("I think | is fine", "The plan.", "I think the plan is fine"),
        ("I think |", "The plan.", "I think the plan."),
        // A name, "I", an abbreviation: in doubt they stay.
        ("I saw | today", "Paris.", "I saw Paris. today"),
        ("maybe | go", "I", "maybe I go"),
        ("at 5 | sharp", "p.m.", "at 5 p.m. sharp"),
        ("we met IT, | too", "US", "we met IT, US too"),
        ("Done. |", "The plan.", "Done. The plan."),
    ] {
        let mut it = Field::new(field);
        it.settle(heard);
        assert_eq!(it.text, want, "{field}");
    }
    let mut it = Field::new("ich sehe | dort");
    it.words.set_language("de");
    it.settle("Häuser.");
    assert_eq!(it.text, "ich sehe Häuser. dort", "a German noun");
}

#[test]
fn a_full_stop_held_back_returns_when_the_speech_goes_on() {
    let mut it = Field::new("so | then");
    it.settle("the plan works.");
    assert_eq!(it.text, "so the plan works then");
    it.settle("the plan works. And well.");
    assert_eq!(it.text, "so the plan works. And well then");
}

#[test]
fn another_language_replaces_all_but_what_a_hand_changed() {
    let mut it = Field::new("Note: |");
    it.settle("chow mondo bello");
    let mondo = it.find("mondo");
    it.change(mondo, "Mondo");
    it.words.set_language("it");
    let list = words("Ciao mondo bella giornata");
    let (text, caret) = (it.text.clone(), it.selection.clone());
    let writing = it.words.hear_again(&list, 4, &text, caret);
    it.text = writing.text;
    it.selection = writing.selection;
    assert_eq!(it.text, "Note: Ciao Mondo bella giornata");
    assert_eq!(
        it.selection,
        it.find(" bella").start..it.find(" bella").start
    );
}

#[test]
fn the_dictated_part_holds_its_corrections_and_nothing_else() {
    let mut it = Field::new("Before |, after");
    it.hear("one two");
    it.type_in(" and a half").hear("one two three");
    let region = it.words.region(&it.text).expect("it has words");
    assert_eq!(part(&it.text, &region), "one two and a half three");
    // Words in two places: the last ones.
    let mut it = Field::new("A. B.|");
    it.hear("one").click(2).hear("one two");
    let region = it.words.region(&it.text).expect("it has words");
    assert_eq!(
        (part(&it.text, &region), it.text.as_str()),
        ("two", "A. two B. one")
    );
}

#[test]
fn deleting_all_dictated_words_leaves_no_dictated_part() {
    let mut it = Field::new("Keep |");
    it.hear("one two");
    let all = it.find("one two");
    it.change(all, "");
    assert!(it.words.is_empty());
    assert_eq!(it.words.region(&it.text), None);
    it.settle("One two.");
    assert_eq!(it.text, "Keep ");
}

#[test]
fn a_long_speech_rewritten_at_the_end_keeps_its_place() {
    let long: Vec<String> = (0..900).map(|n| format!("word{n}")).collect();
    let loud: Vec<String> = (0..900).map(|n| format!("other{n}")).collect();
    let mut it = Field::new("a |");
    it.hear(&long.join(" ")).settle(&loud.join(" "));
    assert_eq!(it.text, format!("a {}", loud.join(" ")));
}

/// Hands and speech in every order: the text the person typed is always all
/// there, and every range stays a range of the text.
#[test]
fn nothing_typed_is_ever_lost() {
    let speech = [
        "a",
        "a be",
        "I be see",
        "I be sea dee",
        "Aye. Be sea, dee e.",
    ];
    let mut seed = 7_u64;
    let mut roll = |below: usize| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % below.max(1)
    };
    for round in 0..400 {
        let mut it = Field::new("mine |own");
        let mut typed = 0;
        for heard in speech {
            it.hear(heard);
            for _ in 0..roll(3) {
                let at = roll(it.text.len() + 1);
                it.click(at);
                if roll(2) == 0 {
                    it.type_in("#");
                    typed += 1;
                }
            }
            let _ = it.words.region(&it.text);
        }
        let marks = it.text.matches('#').count();
        assert_eq!(marks, typed, "round {round}: {}", it.text);
    }
}

#[test]
fn a_followed_piece_moves_with_the_text_around_it() {
    let text = "one two three";
    let (at, piece) = (4..7, |text: &str, one: &Followed| {
        part(text, &one.at).to_owned()
    });
    for (new, caret, touched, want) in [
        ("ZZ one two three", 3, false, "two"),
        ("one two three four", 18, false, "two"),
        ("one two, three", 8, false, "two"),
        ("two three", 0, false, "two"),
        ("one tXwo three", 6, true, "tXwo"),
        ("one three", 4, true, ""),
    ] {
        let one = follow(at.clone(), text, new, caret);
        assert_eq!(
            (one.touched, piece(new, &one).as_str()),
            (touched, want),
            "{new}"
        );
    }
}
