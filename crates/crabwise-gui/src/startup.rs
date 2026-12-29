//! Desktop invocation, legacy CLI detection and routing to a session.
//! This module does not construct GPUI views or access window state.
use crate::git_merge;
use clap::Parser;
use clap::builder::TypedValueParser;
use crabwise_core::{Algorithm, binary::Alignment};
use crabwise_gui::{Request, review::MergeRequest};
use crabwise_io::folders::{Config, Filter};
use std::{ffi::OsString, path::PathBuf};

#[derive(Parser)]
#[command(
    name = "crabwise",
    version,
    about = "Crabwise · Compare files and folders, merge text",
    after_help = "For terminal commands use crabwise-cli, e.g. crabwise-cli diff LEFT RIGHT."
)]
#[command(group(clap::ArgGroup::new("merge_mode").args(["merge", "base"]).multiple(true)))]
struct Args {
    /// Compare delimited tables without changing either file.
    #[arg(long,conflicts_with_all=["hex","merge_mode","folders","profile","grammars","algorithm","ignore_unimportant","ignore_whitespace","ignore_case","ignore_eol","keep_comments","never_align_diffs","changes_only"])]
    table: bool,
    /// Delimiter (auto, comma, tab, semicolon, pipe, ASCII).
    #[arg(long, requires = "table")]
    delimiter: Option<crabwise_core::table::Delimiter>,
    /// First row contains headers (auto, yes, no).
    #[arg(long, requires = "table")]
    headers: Option<crabwise_core::table::Headers>,
    /// Column mapping (auto, name, position).
    #[arg(long, requires = "table")]
    columns: Option<crabwise_core::table::Columns>,
    /// Row alignment (auto, position, key).
    #[arg(long, requires = "table", requires_if("key", "keys"))]
    rows: Option<crabwise_core::table::Rows>,
    /// Key column name or #N. Repeat for composite keys.
    #[arg(long = "key", requires = "table")]
    keys: Vec<String>,
    /// Open a read-only hexadecimal comparison of two files.
    #[arg(long,visible_alias="binary",conflicts_with_all=["merge_mode","folders","profile","grammars","algorithm","ignore_unimportant","ignore_whitespace","ignore_case","ignore_eol","keep_comments","never_align_diffs","changes_only"])]
    hex: bool,
    /// Align shifted bytes automatically or match offsets (position).
    #[arg(long, requires = "hex")]
    alignment: Option<crabwise_core::binary::Alignment>,
    /// Compare local folders, optionally specifying both roots.
    #[arg(long, conflicts_with = "merge_mode")]
    folders: bool,
    /// Use the text profiles when comparing folders.
    #[arg(long, requires = "folders")]
    text: bool,
    #[arg(long, requires = "folders", value_name = "GLOB")]
    include: Vec<String>,
    #[arg(long, requires = "folders", value_name = "GLOB")]
    exclude: Vec<String>,
    #[arg(long,requires="folders",value_parser=["auto","exact","ignore"])]
    name_case: Option<String>,
    /// Initial folder filter (all, changes, issues or an individual status).
    #[arg(long, requires = "folders", conflicts_with = "changes_only")]
    status: Option<crabwise_io::folders::Filter>,
    /// Open a three-way merge. Without paths, start with empty input panes.
    #[arg(long)]
    merge: bool,
    /// Report success to Git only after saving a resolved merge to --output.
    #[arg(long, requires = "output")]
    git_mergetool: bool,
    #[arg(long, requires = "left")]
    base: Option<PathBuf>,
    /// Preselect a destination. Saving always requires an explicit action.
    #[arg(short = 'o', long, requires = "base")]
    output: Option<PathBuf>,
    #[arg(long, requires = "merge_mode", value_parser=["nearby","direct"])]
    conflicts: Option<String>,
    /// Result encoding, including the BOM choice.
    #[arg(long, requires = "merge_mode")]
    output_encoding: Option<crabwise_core::Encoding>,
    /// Input encoding for all sides (default: auto). Override each side independently.
    #[arg(long, conflicts_with = "hex")]
    encoding: Option<crabwise_core::InputEncoding>,
    #[arg(long, conflicts_with = "hex")]
    left_encoding: Option<crabwise_core::InputEncoding>,
    #[arg(long, conflicts_with = "hex")]
    right_encoding: Option<crabwise_core::InputEncoding>,
    #[arg(long, requires = "base")]
    base_encoding: Option<crabwise_core::InputEncoding>,
    #[arg(requires = "right")]
    left: Option<PathBuf>,
    #[arg(requires = "left")]
    right: Option<PathBuf>,
    /// Text profile. Automatic detection by default.
    #[arg(long)]
    profile: Option<String>,
    #[arg(long = "grammar")]
    grammars: Vec<PathBuf>,
    #[arg(long, default_value = "standard", value_parser = clap::builder::PossibleValuesParser::new(
        Algorithm::NAMED.map(|(name, _)| name)
    ).try_map(|name| name.parse::<Algorithm>()))]
    algorithm: Algorithm,
    #[arg(long)]
    ignore_unimportant: bool,
    #[arg(long)]
    ignore_whitespace: bool,
    #[arg(long)]
    ignore_case: bool,
    #[arg(long)]
    ignore_eol: bool,
    #[arg(long)]
    keep_comments: bool,
    #[arg(long)]
    never_align_diffs: bool,
    #[arg(long)]
    changes_only: bool,
}

impl Args {
    fn encodings(&self) -> [Option<crabwise_core::Encoding>; 2] {
        [self.left_encoding, self.right_encoding].map(|v| v.or(self.encoding).and_then(|e| e.0))
    }
    fn request(self) -> (Request, Option<MergeRequest>) {
        let encodings = self.encodings();
        let mut req = Request::files(
            self.left.unwrap_or_default(),
            self.right.unwrap_or_default(),
        );
        if let Some(profile) = self.profile {
            req.profile = profile;
        }
        req.grammars = self.grammars;
        req.encodings = encodings;
        req.alignment.algorithm = self.algorithm;
        req.ignore_unimportant = self.ignore_unimportant;
        req.separate = self.never_align_diffs;
        req.changes_only = self.changes_only;
        req.options.ignore_case = self.ignore_case;
        req.options.ignore_eol = self.ignore_eol;
        req.options.keep_comments = self.keep_comments;
        req.options.set_ignore_whitespace(self.ignore_whitespace);
        let merge = (self.merge || self.base.is_some()).then(|| {
            let mut r = MergeRequest::from_diff(&req);
            if let Some(base) = self.base {
                r.base = base;
            }
            r.output = self.output;
            r.policy = if self.conflicts.as_deref() == Some("direct") {
                crabwise_core::merge::ConflictPolicy::Direct
            } else {
                Default::default()
            };
            r.encoding = self.output_encoding;
            r.base_encoding = self.base_encoding.or(self.encoding).and_then(|v| v.0);
            r
        });
        (req, merge)
    }
}

/// Accept desktop path pairs (including "diff merge") and direct misplaced
/// CLI commands to crabwise-cli before starting the GPUI event loop.
fn desktop_args(args: &[OsString]) -> Result<Args, clap::Error> {
    let parsed = Args::try_parse_from(args);
    let Some(first) = args.get(1).and_then(|arg| arg.to_str()) else {
        return parsed;
    };
    let command = |word: &str| {
        matches!(
            word,
            "diff"
                | "compare"
                | "merge"
                | "folders"
                | "table"
                | "hex"
                | "binary"
                | "profiles"
                | "help"
        )
    };
    let global = matches!(
        first.split('=').next(),
        Some("--timeout-ms" | "--max-memory-mib" | "--max-myers-work" | "--progress")
    );
    // "help diff" is also a valid CLI invocation. Use "-- help diff" to
    // explicitly pass those two names as files.
    let help = first == "help" && args.get(2).and_then(|s| s.to_str()).is_some_and(command);
    if help || (parsed.is_err() && (command(first) || global)) {
        let hint = if global {
            "Run 'crabwise-cli' with the same arguments.".to_owned()
        } else {
            format!("Run 'crabwise-cli {first}' with the remaining arguments.")
        };
        return Err(clap::Error::raw(
            clap::error::ErrorKind::InvalidSubcommand,
            format!("'crabwise' now opens the desktop app. {hint}\n"),
        ));
    }
    parsed
}

pub(super) enum Start {
    Home,
    Hex([PathBuf; 2], Alignment),
    Table([PathBuf; 2], crabwise_core::table::Config),
    Folders(Box<Config>, Filter),
    BackToFolders,
    Diff(Request),
    Merge(MergeRequest),
}

impl Start {
    #[cfg(any(test, feature = "measure-gui"))]
    pub(super) fn parse<T: Into<std::ffi::OsString> + Clone>(
        args: impl ExactSizeIterator<Item = T>,
    ) -> Self {
        Self::launch(args).0
    }

    pub(super) fn launch<T: Into<std::ffi::OsString> + Clone>(
        args: impl ExactSizeIterator<Item = T>,
    ) -> (Self, Option<git_merge::Session>) {
        if args.len() == 1 {
            return (Self::Home, None);
        }
        let argv = args.map(Into::into).collect::<Vec<_>>();
        let args = desktop_args(&argv).unwrap_or_else(|error| error.exit());
        // Also cover the original Git command: --merge --base BASE LOCAL REMOTE -o MERGED.
        let tool = args
            .output
            .as_ref()
            .filter(|_| args.git_mergetool || args.merge)
            .map(|path| git_merge::Session::new(path.clone()));
        (Self::from_args(args), tool)
    }

    fn from_args(mut args: Args) -> Self {
        if args.table {
            let encodings = args.encodings();
            return Self::Table(
                [
                    args.left.unwrap_or_default(),
                    args.right.unwrap_or_default(),
                ],
                crabwise_core::table::Config {
                    encodings,
                    headers: args.headers.unwrap_or_default(),
                    delimiter: args.delimiter.unwrap_or_default(),
                    columns: args.columns.unwrap_or_default(),
                    rows: match args.rows {
                        Some(crabwise_core::table::Rows::Key) => crabwise_core::table::Rows::Auto,
                        other => other.unwrap_or_default(),
                    },
                    keys: args.keys,
                },
            );
        }
        if args.hex {
            return Self::Hex(
                [
                    args.left.unwrap_or_default(),
                    args.right.unwrap_or_default(),
                ],
                args.alignment.unwrap_or_default(),
            );
        }
        let folders = args.folders
            || (!args.merge
                && args.base.is_none()
                && args.left.as_ref().is_some_and(|p| p.is_dir())
                && args.right.as_ref().is_some_and(|p| p.is_dir()));
        if folders {
            let mut cfg = Config::new(
                args.left.clone().unwrap_or_default(),
                args.right.clone().unwrap_or_default(),
            );
            cfg.include = std::mem::take(&mut args.include);
            cfg.exclude = std::mem::take(&mut args.exclude);
            cfg.ignore_name_case = match args.name_case.as_deref() {
                Some("ignore") => true,
                Some("exact") => false,
                _ => cfg.ignore_name_case,
            };
            let filter = args.status.unwrap_or(if args.changes_only {
                Filter::Changes
            } else {
                Filter::All
            });
            let text = args.text || args.profile.is_some() || args.encodings() != [None; 2];
            let (req, _) = args.request();
            if text
                || !req.grammars.is_empty()
                || req.ignore_unimportant
                || req.options != Default::default()
                || req.separate
                || req.alignment.algorithm != Algorithm::Standard
            {
                cfg.text = Some(crabwise_gui::tree::rules(&req));
            }
            return Self::Folders(Box::new(cfg), filter);
        }
        let (req, merge) = args.request();
        match merge {
            Some(m) => Self::Merge(m),
            None => Self::Diff(req),
        }
    }

    pub(super) fn blank(merge: bool) -> Self {
        let diff = Request::files(PathBuf::new(), PathBuf::new());
        if merge {
            Self::Merge(MergeRequest::from_diff(&diff))
        } else {
            Self::Diff(diff)
        }
    }

    pub(super) fn table() -> Self {
        Self::Table(Default::default(), Default::default())
    }
    pub(super) fn hex() -> Self {
        Self::Hex(Default::default(), Alignment::Auto)
    }

    pub(super) fn folders() -> Self {
        Self::Folders(
            Box::new(Config::new(PathBuf::new(), PathBuf::new())),
            Filter::All,
        )
    }

    pub(super) fn files(paths: &[PathBuf]) -> Option<Self> {
        Some(match paths {
            [l] if l.is_dir() => Self::Folders(
                Box::new(Config::new(l.clone(), PathBuf::new())),
                Filter::All,
            ),
            [l, r] if l.is_dir() && r.is_dir() => {
                Self::Folders(Box::new(Config::new(l.clone(), r.clone())), Filter::All)
            }
            [l] => Self::Diff(Request::files(l.clone(), PathBuf::new())),
            [l, r] => Self::Diff(Request::files(l.clone(), r.clone())),
            [l, b, r] => Self::Merge(MergeRequest::files(b.clone(), l.clone(), r.clone())),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod args_tests {
    use super::{Algorithm, Args, PathBuf};
    use clap::Parser;
    use crabwise_core::{Encoding, merge::ConflictPolicy};

    #[test]
    fn input_encodings_are_independent_from_each_other_and_from_the_output() {
        let (_, m) = Args::try_parse_from([
            "crabwise",
            "--base",
            "base",
            "a",
            "b",
            "--encoding",
            "cp850",
            "--base-encoding",
            "utf16-be",
            "--left-encoding",
            "auto",
            "--output-encoding",
            "windows-1252",
        ])
        .unwrap()
        .request();
        let mut r = m.unwrap();
        assert_eq!(r.diff.encodings, [None, Some(Encoding::Cp850)]);
        assert_eq!(r.base_encoding, Some(Encoding::Utf16Be));
        assert_eq!(r.encoding, Some(Encoding::Windows1252));
        r.open(2, "other".into());
        assert_eq!(r.diff.encodings, [None, None]);
        r.open(0, "new-base".into());
        assert_eq!(r.base_encoding, None);
        assert!(
            Args::try_parse_from(["crabwise", "--hex", "--encoding", "utf8", "a", "b"]).is_err()
        );
    }

    #[test]
    fn merge_mode_preserves_diff_options_and_output_intent() {
        let (_, startup) = Args::try_parse_from([
            "gui",
            "--base",
            "base.txt",
            "a.txt",
            "b.txt",
            "-o",
            "result.txt",
            "--conflicts",
            "direct",
            "--algorithm",
            "myers",
            "--never-align-diffs",
            "--output-encoding",
            "utf16-le",
        ])
        .unwrap()
        .request();
        let r = startup.unwrap();
        assert!(r.ready() && r.diff.separate);
        assert_eq!(r.diff.alignment.algorithm, Algorithm::Myers);
        assert_eq!(r.policy, ConflictPolicy::Direct);
        assert_eq!(r.encoding, Some(Encoding::Utf16Le));
        assert_eq!(r.output, Some("result.txt".into()));
        assert_eq!(
            r.paths().map(|p| p.to_str().unwrap()),
            ["base.txt", "a.txt", "b.txt"]
        );
    }

    #[test]
    fn empty_and_partial_requests_keep_their_options_and_inputs() {
        let args = |items: &[&str]| Args::try_parse_from(items).unwrap().request().1;
        assert!(args(&["gui", "a", "b"]).is_none());
        let empty = args(&["gui", "--merge", "--algorithm", "patience"]).unwrap();
        assert!(!empty.ready());
        assert!(empty.paths().iter().all(|p| p.as_os_str().is_empty()));
        assert_eq!(empty.diff.alignment.algorithm, Algorithm::Patience);
        let pair = args(&["gui", "--merge", "a", "b"]).unwrap();
        assert!(!pair.ready() && pair.base.as_os_str().is_empty());
        assert_eq!(pair.diff.paths, [PathBuf::from("a"), PathBuf::from("b")]);
        assert!(Args::try_parse_from(["gui", "--base", "x"]).is_err());
        assert!(Args::try_parse_from(["gui", "a", "b", "--conflicts", "direct"]).is_err());
        assert!(Args::try_parse_from(["gui", "a", "b", "-o", "out"]).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::{Args, Filter, OsString, Start, desktop_args};
    use clap::Parser;
    #[test]
    fn table_and_folder_sessions_honor_per_file_encoding_overrides() {
        use crabwise_core::Encoding::Cp850;
        for mode in ["--table", "--folders"] {
            let session = Start::parse(
                [
                    "crabwise",
                    mode,
                    "a",
                    "b",
                    "--encoding",
                    "cp850",
                    "--right-encoding",
                    "auto",
                ]
                .into_iter(),
            );
            let encodings = match session {
                Start::Table(_, cfg) => cfg.encodings,
                Start::Folders(cfg, _) => cfg.text.unwrap().encodings,
                _ => panic!("expected {mode}"),
            };
            assert_eq!(encodings, [Some(Cp850), None]);
        }
    }

    #[test]
    fn table_flags_are_scoped_to_table_sessions() {
        assert!(
            matches!(Start::parse(["gui","--table","x","y","--key","id","--delimiter","tab"].into_iter()), Start::Table(_,cfg) if cfg.keys==["id"])
        );
        for other in ["--hex", "--folders", "--merge"] {
            assert!(Args::try_parse_from(["gui", "--table", other]).is_err());
        }
        assert!(Args::try_parse_from(["gui", "--key", "id"]).is_err());
        assert!(Args::try_parse_from(["gui", "--table", "--rows", "key"]).is_err());
        assert!(Args::try_parse_from(["gui", "--table", "--rows", "key", "--key", "id"]).is_ok());
    }
    #[test]
    fn hex_has_a_separate_read_only_start_mode() {
        use super::Alignment;
        assert!(matches!(
            Start::parse(["gui", "--hex"].into_iter()),
            Start::Hex(_, Alignment::Auto)
        ));
        assert!(
            matches!(Start::parse(["gui","--hex","a","b","--alignment","position"].into_iter()), Start::Hex(p,Alignment::Position) if p[0]==std::path::Path::new("a"))
        );
        for flag in ["--folders", "--merge", "--ignore-case"] {
            assert!(Args::try_parse_from(["gui", "--hex", flag]).is_err());
        }
    }
    #[test]
    fn folder_startup_preserves_rules_and_status() {
        let start = |args: &[&str]| Start::parse(args.iter().copied());
        assert!(
            matches!(start(&["gui", "--folders"]), Start::Folders(c, Filter::All) if c.roots[0].as_os_str().is_empty())
        );
        assert!(
            matches!(start(&["gui", ".", ".", "--changes-only"]), Start::Folders(c, Filter::Changes) if c.text.is_none())
        );
        let configured = start(&[
            "gui",
            "--folders",
            "left",
            "right",
            "--status",
            "issues",
            "--profile",
            "auto",
            "--name-case",
            "exact",
            "--exclude",
            "target",
        ]);
        assert!(
            matches!(configured, Start::Folders(c, Filter::Issues) if c.text.is_some() && !c.ignore_name_case && c.exclude == ["target"])
        );
        assert!(Args::try_parse_from(["gui", "--folders", "--merge"]).is_err());
        assert!(matches!(
            Start::files(&[".".into(), ".".into()]),
            Some(Start::Folders(_, Filter::All))
        ));
    }

    #[test]
    fn legacy_commands_fail_before_launch_but_command_names_can_be_files() {
        let parse = |args: &[&str]| {
            let argv = std::iter::once("crabwise")
                .chain(args.iter().copied())
                .map(OsString::from)
                .collect::<Vec<_>>();
            desktop_args(&argv)
        };
        for args in [
            &["diff", "a", "b"][..],
            &["merge", "--base", "base", "left", "right", "-o", "result"],
            &["compare", "a", "b"],
            &["table", "a", "b", "--key", "id"],
            &["hex", "--alignment", "auto", "a", "b"],
            &["binary", "a", "b"],
            &["folders", "a", "b"],
            &["profiles"],
            &["profiles", "--show", "cpp"],
            &["diff", "--help"],
            &["help", "merge"],
            &["--timeout-ms=1", "diff", "a", "b"],
        ] {
            let error = parse(args).err().expect("legacy invocation");
            assert_eq!(error.exit_code(), 2);
            assert!(error.to_string().contains("crabwise-cli"));
        }
        for args in [
            &["diff", "merge"][..],
            &["merge", "diff", "--ignore-case"],
            &["--", "help", "diff"],
            &["--base", "base", "diff", "merge"],
            &[
                "--git-mergetool",
                "--base",
                "base",
                "merge",
                "diff",
                "-o",
                "out",
            ],
        ] {
            assert!(parse(args).is_ok(), "{args:?}");
        }
        assert!(
            !parse(&["--not-a-flag"])
                .err()
                .unwrap()
                .to_string()
                .contains("crabwise-cli")
        );
    }

    #[test]
    fn git_exit_contract_is_scoped_to_the_launch_invocation() {
        let merge = ["--base", "base", "left", "right", "-o", "result"];
        for flag in ["--git-mergetool", "--merge"] {
            let args = ["gui", flag].into_iter().chain(merge).collect::<Vec<_>>();
            let (start, tool) = Start::launch(args.into_iter());
            assert!(matches!(start, Start::Merge(_)));
            assert!(tool.unwrap().is_destination(std::path::Path::new("result")));
        }
        assert!(Args::try_parse_from(["gui", "--git-mergetool"]).is_err());
        assert!(Args::try_parse_from(["gui", "--git-mergetool", "-o", "out"]).is_err());
        for args in [
            &["gui", "--merge"][..],
            &["gui", "a", "b"],
            &["gui", "--base", "b", "l", "r", "-o", "out"],
        ] {
            assert!(Start::launch(args.iter().copied()).1.is_none());
        }
    }

    #[test]
    fn startup_routes_files_and_git_directly() {
        let start = |args: &[&str]| Start::parse(args.iter().copied());
        assert!(matches!(start(&["gui"]), Start::Home));
        assert!(
            matches!(start(&["gui","--merge"]), Start::Merge(m) if m.paths().iter().all(|p| p.as_os_str().is_empty()))
        );
        assert!(
            matches!(start(&["gui","--ignore-case"]), Start::Diff(r) if !r.ready() && r.options.ignore_case)
        );
        assert!(matches!(start(&["gui","l","r"]),Start::Diff(r) if r.ready()));
        assert!(
            matches!(start(&["gui","--base","b","-o","out","l","r"]),Start::Merge(m) if m.output == Some("out".into()))
        );
        assert!(
            matches!(Start::files(&["l".into(),"b".into(),"r".into()]),Some(Start::Merge(m)) if m.base == std::path::Path::new("b") && m.output.is_none())
        );
    }
}
