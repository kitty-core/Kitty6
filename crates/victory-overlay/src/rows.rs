//! One model for every line of the overlay (trainer features and settings
//! alike), so the mouse, the keyboard and a pad move through them the same
//! way: a list of rows, one picked, each with a value it shows and the
//! actions it takes.

/// What a row shows on its right.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Value {
    /// ON or OFF.
    Toggle(bool),
    /// A value stepped with left and right (shown between arrows).
    Pick(String),
    /// Runs something (the text is the button's).
    Button(&'static str),
    /// Only shows something (a read-out).
    Info(String),
    /// Text typed in: Enter starts and ends the edit.
    Edit(String),
    /// Keys bound to a button: Enter, then a key.
    Keys(String),
}

/// Whether a row can do what it says now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Avail {
    Ready,
    /// Works, but rests on something not confirmed in this game (why).
    Experimental(String),
    /// Cannot run now (why, in plain words).
    Off(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Row {
    /// Stable: favourites and the picked row are kept by it.
    pub id: String,
    pub label: String,
    /// The category or section it is listed under.
    pub group: &'static str,
    /// A line or two on what it does, shown for the picked row.
    pub help: String,
    pub value: Value,
    pub avail: Avail,
    /// Settings: applies at the next start only.
    pub restart: bool,
    /// Settings: differs from what this start runs with.
    pub changed: bool,
    /// Trainer rows can be favourites: whether this one is.
    pub fav: Option<bool>,
}

impl Row {
    pub(crate) fn new(id: impl Into<String>, group: &'static str, label: impl Into<String>, value: Value) -> Row {
        Row {
            id: id.into(),
            label: label.into(),
            group,
            help: String::new(),
            value,
            avail: Avail::Ready,
            restart: false,
            changed: false,
            fav: None,
        }
    }

    pub(crate) fn help(mut self, help: impl Into<String>) -> Row {
        self.help = help.into();
        self
    }

    pub(crate) fn avail(mut self, avail: Avail) -> Row {
        self.avail = avail;
        self
    }

    /// Whether the row matches a search (every word, in the label, group or help).
    pub(crate) fn matches(&self, search: &str) -> bool {
        let hay = format!("{} {} {}", self.label, self.group, self.help).to_lowercase();
        search.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
    }
}

/// What the player did to a row.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    /// Enter, A, a click: toggle, run, or start an edit.
    Activate,
    /// Left and right (`big`: with Shift, ten steps).
    Step(i32, bool),
    /// Delete: removes what can be removed (a saved place, a key binding).
    Delete,
    /// An edit ended with Enter: the text.
    Text(String),
}

/// What an act did, for the toast and the status line: `Ok` says what
/// changed, `Err` why nothing did.
pub(crate) type Outcome = Result<String, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_matches_every_word_anywhere() {
        let row = Row::new("player.god", "Player", "God mode", Value::Toggle(false)).help("Nothing hurts you.");
        assert!(row.matches("god"));
        assert!(row.matches("PLAYER hurts"));
        assert!(!row.matches("god vehicle"));
        assert!(row.matches(""));
    }
}
