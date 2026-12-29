//! One set of text comparison rules for the two-way and three-way desktop models.
use crabwise_core::{AlignmentOptions, Document, Operation, Options, Pairing, Rules, View};
use crabwise_io::{read_text_as, resolve_profile};
use std::path::{Path, PathBuf};

pub(crate) struct Compiled {
    pub rules: Rules,
    pub profiles: Vec<String>,
    pub matches_auto: bool,
}

#[derive(Clone)]
pub struct Request {
    pub paths: [PathBuf; 2],
    pub encodings: [Option<crabwise_core::Encoding>; 2],
    pub grammars: Vec<PathBuf>,
    pub library: crabwise_io::grammars::Session,
    pub profile: String,
    pub alignment: AlignmentOptions,
    pub options: Options,
    pub ignore_unimportant: bool,
    pub separate: bool,
    pub changes_only: bool,
}

impl Request {
    pub fn files(left: PathBuf, right: PathBuf) -> Self {
        Self {
            paths: [left, right],
            encodings: [None; 2],
            grammars: Vec::new(),
            library: Default::default(),
            profile: "auto".into(),
            alignment: AlignmentOptions::default(),
            options: Options::default(),
            ignore_unimportant: false,
            separate: false,
            changes_only: false,
        }
    }

    pub fn open(&mut self, side: usize, path: PathBuf) {
        self.library = self.library.fresh();
        self.paths[side] = path;
        self.encodings[side] = None;
    }

    pub fn ready(&self) -> bool {
        self.paths.iter().all(|p| !p.as_os_str().is_empty())
    }

    pub(crate) fn read(&self, side: usize, op: &Operation) -> Result<Document, String> {
        read_text_as(&self.paths[side], self.encodings[side], op)
    }

    pub(crate) fn pairing(&self) -> Pairing {
        if self.separate {
            Pairing::Separate
        } else {
            Pairing::ByPosition
        }
    }

    pub(crate) fn view(&self, inline: bool) -> View {
        View {
            pairing: self.pairing(),
            ignore_unimportant: self.ignore_unimportant,
            inline,
        }
    }

    pub(crate) fn compile(&self, base: Option<&Path>) -> Result<Compiled, String> {
        let registry = self.library.load(&self.grammars)?;
        let [left, right] = self.paths.each_ref();
        let mut options = self.options.clone();
        options.profile = resolve_profile(&registry, &self.profile, left, right, base)?;
        let matches_auto = self.profile == "auto"
            || options.profile == resolve_profile(&registry, "auto", left, right, base)?;
        let profiles = registry.iter().map(|g| g.name.clone()).collect();
        let rules = Rules::with_registry(options, &registry)?;
        Ok(Compiled {
            rules,
            profiles,
            matches_auto,
        })
    }
}
