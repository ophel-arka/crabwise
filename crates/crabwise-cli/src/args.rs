use clap::builder::TypedValueParser;
use clap::{Args, Parser, Subcommand, ValueEnum};
use crabwise_core::{
    Algorithm, AlignmentOptions, GrammarRegistry, Options, Pairing, Priority, Rules, View,
};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "crabwise-cli",
    version,
    about = "Crabwise — compare local files or folders and merge two revisions against a base",
    after_help = "Exit codes: 0 identical, filtered equivalent or merged, 1 different or unresolved, 2 error"
)]
pub struct Cli {
    #[command(flatten)]
    pub execution: crate::execution::Execution,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Compare delimited tables by record, position or a unique key.
    Table(crate::table::TableArgs),
    /// Locate changed byte ranges in two files without decoding or modifying them.
    #[command(visible_alias = "binary")]
    Hex(crate::hex::HexArgs),
    /// Compare local folder trees recursively, without modifying either side.
    Folders(crate::folders::FolderArgs),
    /// Combine two revisions relative to a base. No partial output on unresolved conflicts.
    Merge(crate::merge_cmd::MergeArgs),
    /// List profiles and filename extensions, or export a resolved profile as JSON.
    Profiles {
        #[command(flatten)]
        grammars: Grammars,
        /// Display one resolved grammar.
        #[arg(long)]
        show: Option<String>,
    },
    /// Compare bytes (also binary), or classify text when rules or JSON are requested.
    Compare(Inputs),
    /// Unified UTF-8 patch by default. Use --format json for logical rows.
    Diff {
        #[command(flatten)]
        inputs: Inputs,
        /// Lines of context in the unified patch.
        #[arg(short = 'U', long, default_value_t = 3)]
        context_lines: usize,
    },
}

impl Command {
    pub fn json(&self) -> bool {
        match self {
            Self::Compare(inputs) | Self::Diff { inputs, .. } => inputs.format == Format::Json,
            Self::Folders(args) => args.format == Format::Json,
            Self::Hex(args) => args.format == Format::Json,
            Self::Table(args) => args.format == Format::Json,
            Self::Merge(args) => args.format == Format::Json,
            Self::Profiles { show, .. } => show.is_some(),
        }
    }
}

#[derive(Args)]
pub struct Grammars {
    /// Load a UTF-8 JSON grammar or array. May be repeated in dependency order.
    #[arg(long = "grammar", value_name = "FILE")]
    files: Vec<PathBuf>,
    /// Include the desktop grammar folder before explicit --grammar files.
    #[arg(long)]
    user_grammars: bool,
}

impl Grammars {
    fn is_empty(&self) -> bool {
        self.files.is_empty() && !self.user_grammars
    }
    fn session(&self) -> Result<crabwise_io::grammars::Session, String> {
        if !self.user_grammars {
            return Ok(Default::default());
        }
        let library = crabwise_io::grammars::Library::user()
            .ok_or("cannot locate the user grammar directory")?;
        Ok(library.session())
    }
    pub fn load(&self, diagnostics: bool) -> Result<GrammarRegistry, String> {
        let session = self.session()?;
        if diagnostics && let Some(catalog) = session.catalog() {
            for err in &catalog.errors {
                eprintln!("crabwise-cli: {err}");
            }
        }
        session.load(&self.files)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Format {
    Text,
    Json,
}

#[derive(Args)]
pub struct Inputs {
    #[command(flatten)]
    pub text: TextInputs,
    #[arg(long, value_enum, default_value = "text")]
    pub format: Format,
    /// Include alignment decisions and counters in JSON.
    #[arg(long)]
    diagnostics: bool,
    /// Filter unimportant changes, substitutions and encoding changes for display and exit code.
    #[arg(long)]
    pub ignore_unimportant: bool,
    /// Include intra-line UTF-8 ranges in JSON.
    #[arg(long)]
    inline: bool,
}

#[derive(Args)]
pub struct Encodings {
    /// Input encoding for all files (default auto). Use a name such as windows-1252 or utf16-le.
    #[arg(long, default_value = "auto")]
    pub encoding: crabwise_core::InputEncoding,
    /// Override the left input only. Auto checks the BOM, then strict UTF-8.
    #[arg(long)]
    left_encoding: Option<crabwise_core::InputEncoding>,
    /// Override the right input only.
    #[arg(long)]
    right_encoding: Option<crabwise_core::InputEncoding>,
}

impl Encodings {
    pub fn pair(&self) -> [Option<crabwise_core::Encoding>; 2] {
        [self.left_encoding, self.right_encoding].map(|input| input.unwrap_or(self.encoding).0)
    }
}

#[derive(Args)]
pub struct TextInputs {
    #[command(flatten)]
    pub encodings: Encodings,
    /// Text alignment (default standard). Plain unified patches use exact Myers.
    #[arg(long, value_parser = clap::builder::PossibleValuesParser::new(
        Algorithm::NAMED.map(|(name, _)| name)
    ).try_map(|name| name.parse::<Algorithm>()))]
    algorithm: Option<Algorithm>,
    /// Byte similarity for standard or patience. Disabled for separate rows.
    #[arg(long,value_parser=["on","off"])]
    similarity: Option<String>,
    /// Standard window width, also used by Patience fallback (default 2000).
    #[arg(long)]
    skew_tolerance: Option<usize>,
    /// Limit weighted alignment work per comparison (default 100000000).
    #[arg(long)]
    max_work: Option<u64>,
    pub left: PathBuf,
    pub right: PathBuf,
    #[command(flatten)]
    grammars: Grammars,
    /// Text profile, default auto on both sides. See 'crabwise-cli profiles'.
    #[arg(long)]
    profile: Option<String>,
    /// Treat comments as significant in language profiles.
    #[arg(long)]
    keep_comments: bool,
    /// Fold case outside string literals.
    #[arg(long)]
    ignore_case: bool,
    #[arg(long)]
    ignore_leading_space: bool,
    #[arg(long)]
    ignore_inner_space: bool,
    #[arg(long)]
    ignore_trailing_space: bool,
    /// Ignore leading, inner and trailing spaces and tabs.
    #[arg(long)]
    ignore_whitespace: bool,
    #[arg(long)]
    ignore_blank_lines: bool,
    /// Allow isolated lines without significant text to be unimportant.
    #[arg(long)]
    ignore_unimportant_orphans: bool,
    #[arg(long)]
    ignore_eol: bool,
    /// Keep unmatched rows separate for display. Merge still checks overlapping replacements.
    #[arg(long)]
    never_align_diffs: bool,
    /// Classify equivalent text using ordered regexes and literal replacements.
    #[arg(long,num_args=2,value_names=["REGEX","LITERAL"],action=clap::ArgAction::Append)]
    replace: Vec<String>,
    /// Add an ordered weight rule (wp1 through wp5). Myers does not use weights.
    #[arg(long,num_args=2,value_names=["PRIORITY","REGEX"],action=clap::ArgAction::Append)]
    weight: Vec<String>,
}

impl TextInputs {
    pub fn folder_text(
        &self,
        explicit: bool,
        ignore_unimportant: bool,
    ) -> Result<Option<crabwise_io::folders::Text>, String> {
        let options = self.options()?;
        if !explicit
            && self.encodings.pair() == [None; 2]
            && !ignore_unimportant
            && self.profile.is_none()
            && self.grammars.is_empty()
            && !self.tuning()
            && self.algorithm.is_none()
            && !self.never_align_diffs
            && options == Options::default()
        {
            return Ok(None);
        }
        Ok(Some(crabwise_io::folders::Text {
            encodings: self.encodings.pair(),
            profile: self.profile.clone().unwrap_or_else(|| "auto".into()),
            grammars: self.grammars.files.clone(),
            library: self.grammars.session()?,
            alignment: self.alignment(false)?,
            options,
            view: View {
                pairing: self.pairing(),
                ignore_unimportant,
                inline: false,
            },
        }))
    }

    fn tuning(&self) -> bool {
        self.similarity.is_some() || self.skew_tolerance.is_some() || self.max_work.is_some()
    }

    fn alignment(&self, diagnostics: bool) -> Result<AlignmentOptions, String> {
        let algorithm = self.algorithm.unwrap_or_default();
        if self.tuning() && matches!(algorithm, Algorithm::Myers | Algorithm::Position) {
            return Err(
                "--similarity, --skew-tolerance and --max-work require standard or patience".into(),
            );
        }
        let mut alignment = AlignmentOptions {
            algorithm,
            similarity: self.similarity.as_deref().map(|v| v == "on"),
            diagnostics,
            ..Default::default()
        };
        if let Some(value) = self.max_work {
            alignment.max_work = value;
        }
        if let Some(value) = self.skew_tolerance {
            alignment.skew_tolerance = value;
        }
        Ok(alignment)
    }

    fn options(&self) -> Result<Options, String> {
        let mut options = Options {
            keep_comments: self.keep_comments,
            ignore_case: self.ignore_case,
            ignore_leading_space: self.ignore_leading_space || self.ignore_whitespace,
            ignore_inner_space: self.ignore_inner_space || self.ignore_whitespace,
            ignore_trailing_space: self.ignore_trailing_space || self.ignore_whitespace,
            ignore_blank_lines: self.ignore_blank_lines,
            ignore_unimportant_orphans: self.ignore_unimportant_orphans,
            ignore_eol: self.ignore_eol,
            ..Default::default()
        };
        for pair in self.weight.as_chunks::<2>().0 {
            let priority = match pair[0].as_str() {
                "wp1" => Priority::Wp1,
                "wp2" => Priority::Wp2,
                "wp3" => Priority::Wp3,
                "wp4" => Priority::Wp4,
                "wp5" => Priority::Wp5,
                other => {
                    return Err(format!(
                        "invalid priority {other}, expected wp1 through wp5"
                    ));
                }
            };
            options.weights.push((priority, pair[1].clone()));
        }
        for pair in self.replace.as_chunks::<2>().0 {
            options
                .substitutions
                .push((pair[0].clone(), pair[1].clone()));
        }
        Ok(options)
    }

    fn compile(&self, mut options: Options, base: Option<&Path>) -> Result<Rules, String> {
        let registry = self.grammars.load(base.is_none())?;
        options.profile = crabwise_io::resolve_profile(
            &registry,
            self.profile.as_deref().unwrap_or("auto"),
            &self.left,
            &self.right,
            base,
        )?;
        Rules::with_registry(options, &registry)
    }

    fn pairing(&self) -> Pairing {
        if self.never_align_diffs {
            Pairing::Separate
        } else {
            Pairing::ByPosition
        }
    }

    pub fn merge_rules(&self, base: &Path) -> Result<(Rules, Pairing, AlignmentOptions), String> {
        Ok((
            self.compile(self.options()?, Some(base))?,
            self.pairing(),
            self.alignment(false)?,
        ))
    }
}

impl Inputs {
    pub fn rules(&self) -> Result<Option<(Rules, View, AlignmentOptions)>, String> {
        if self.diagnostics && self.format != Format::Json {
            return Err("--diagnostics requires --format json".into());
        }
        if self.inline && self.format != Format::Json {
            return Err("--inline requires --format json".into());
        }
        let options = self.text.options()?;
        let alignment = self.text.alignment(self.diagnostics)?;
        if self.format == Format::Text
            && !self.text.tuning()
            && matches!(self.text.algorithm, None | Some(Algorithm::Myers))
            && self.text.profile.is_none()
            && self.text.grammars.is_empty()
            && !self.text.never_align_diffs
            && !self.ignore_unimportant
            && options == Options::default()
        {
            return Ok(None);
        }
        let view = View {
            pairing: self.text.pairing(),
            inline: self.inline,
            ignore_unimportant: self.ignore_unimportant,
        };
        Ok(Some((self.text.compile(options, None)?, view, alignment)))
    }
}
