//! A Queue job kind as one typed value. The database, the tools and the UI keep the string
//! names ([`Kind::as_str`]); the Queue's lists of kinds ([`KINDS`], [`MODEL_KINDS`],
//! [`SIDE_KINDS`], the long runs) are built from the answers here, so a new kind is one
//! enum arm that won't compile until each answer is given.

use std::sync::LazyLock;

/// A kind of Queue job. The order is the order [`KINDS`] lists them in (the `queue` tool's
/// schema and the unknown-kind error).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    ResumeRun,
    DownloadOriginals,
    FreeUpSpace,
    SendPhotos,
    Backup,
    LearnEdits,
    RankPresets,
    TagPhotos,
    Analyze,
    Denoise,
    DenoiseFull,
    PreEditShoot,
    DownloadModel,
    Suggest,
    SuggestShoot,
    MatchHero,
    CullShoot,
    CheckShoot,
    RenderPreviews,
    CompressOriginals,
    ConvertEdits,
}

use Kind::*;

impl Kind {
    /// Every kind, in [`KINDS`] order.
    pub const ALL: [Kind; 21] = [
        ResumeRun,
        DownloadOriginals,
        FreeUpSpace,
        SendPhotos,
        Backup,
        LearnEdits,
        RankPresets,
        TagPhotos,
        Analyze,
        Denoise,
        DenoiseFull,
        PreEditShoot,
        DownloadModel,
        Suggest,
        SuggestShoot,
        MatchHero,
        CullShoot,
        CheckShoot,
        RenderPreviews,
        CompressOriginals,
        ConvertEdits,
    ];

    /// The name stored in the `jobs` table and used by the tools.
    pub const fn as_str(self) -> &'static str {
        match self {
            ResumeRun => "resume_run",
            DownloadOriginals => "download_originals",
            FreeUpSpace => "free_up_space",
            SendPhotos => "send_photos",
            Backup => "backup",
            LearnEdits => "learn_edits",
            RankPresets => "rank_presets",
            TagPhotos => "tag_photos",
            Analyze => "analyze",
            Denoise => "denoise",
            DenoiseFull => "denoise_full",
            PreEditShoot => "pre_edit_shoot",
            DownloadModel => "download_model",
            Suggest => "suggest",
            SuggestShoot => "suggest_shoot",
            MatchHero => "match_hero",
            CullShoot => "cull_shoot",
            CheckShoot => "check_shoot",
            RenderPreviews => "render_previews",
            CompressOriginals => "compress_originals",
            ConvertEdits => "convert_edits",
        }
    }

    /// The kind a name stands for; `rate_shoot` is the old name of `cull_shoot`.
    pub fn parse(name: &str) -> Option<Kind> {
        if name == RATE_SHOOT {
            return Some(CullShoot);
        }
        Kind::ALL.into_iter().find(|k| k.as_str() == name)
    }

    /// Runs a big model (the local LLM, or AI Denoise's minutes per Photo), so it waits for
    /// an idle Mac ([`super::QueueConfig::idle_only`]).
    pub const fn needs_model(self) -> bool {
        match self {
            Suggest | SuggestShoot | MatchHero | CullShoot | RankPresets | TagPhotos | Denoise
            | DenoiseFull => true,
            ResumeRun | DownloadOriginals | FreeUpSpace | SendPhotos | Backup | LearnEdits
            | Analyze | PreEditShoot | DownloadModel | CheckShoot | RenderPreviews
            | CompressOriginals | ConvertEdits => false,
        }
    }

    /// Runs in the side lane, beside the main lane's job ([`super::Lane`]).
    pub const fn side_lane(self) -> bool {
        match self {
            Denoise | DenoiseFull => true,
            ResumeRun | DownloadOriginals | FreeUpSpace | SendPhotos | Backup | LearnEdits
            | RankPresets | TagPhotos | Analyze | PreEditShoot | DownloadModel | Suggest
            | SuggestShoot | MatchHero | CullShoot | CheckShoot | RenderPreviews
            | CompressOriginals | ConvertEdits => false,
        }
    }

    /// A long model run (a whole-Shoot cull, a Shoot's Suggestions fanning out, or its
    /// tagging): it waits for overnight or Run now even when the Mac is idle.
    pub const fn long_run(self) -> bool {
        match self {
            SuggestShoot | CullShoot | TagPhotos => true,
            ResumeRun | DownloadOriginals | FreeUpSpace | SendPhotos | Backup | LearnEdits
            | RankPresets | Analyze | Denoise | DenoiseFull | PreEditShoot | DownloadModel
            | Suggest | MatchHero | CheckShoot | RenderPreviews | CompressOriginals
            | ConvertEdits => false,
        }
    }
}

/// The old name of `cull_shoot`, still accepted when queueing.
const RATE_SHOOT: &str = "rate_shoot";

fn names(keep: impl Fn(Kind) -> bool) -> Vec<&'static str> {
    Kind::ALL
        .into_iter()
        .filter(|&k| keep(k))
        .map(Kind::as_str)
        .collect()
}

/// Every name `enqueue` accepts: each [`Kind`], and `rate_shoot` after `cull_shoot`.
pub static KINDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut all = names(|_| true);
    let at = all.iter().position(|&k| k == CullShoot.as_str()).unwrap() + 1;
    all.insert(at, RATE_SHOOT);
    all
});

/// The kinds that run a big model ([`Kind::needs_model`]). The open Photo's always run.
pub static MODEL_KINDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| names(Kind::needs_model));

/// The kinds the side lane runs beside the main lane's job ([`Kind::side_lane`]).
pub static TRANSFER_KINDS: &[&str] = &["backup", "free_up_space", "download_originals"];
pub static OTHER_LANES: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| SIDE_KINDS.iter().chain(TRANSFER_KINDS).copied().collect());
pub static SIDE_KINDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| names(Kind::side_lane));

/// Long model runs ([`Kind::long_run`]).
pub(super) static LONG_KINDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| names(Kind::long_run));

/// Long runs and the side lane's kinds: what an idle but busy Mac holds.
pub(super) static LONG_AND_SIDE_KINDS: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| names(|k| k.long_run() || k.side_lane()));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_parses_back_to_its_kind() {
        for k in Kind::ALL {
            assert_eq!(Kind::parse(k.as_str()), Some(k));
        }
        assert_eq!(Kind::parse("rate_shoot"), Some(CullShoot));
        assert_eq!(Kind::parse("nope"), None);
        assert_eq!(KINDS.len(), Kind::ALL.len() + 1);
    }

    fn set<'a>(v: &[&'a str]) -> Vec<&'a str> {
        let mut v = v.to_vec();
        v.sort();
        v
    }

    #[test]
    fn the_lists_are_what_they_were_as_strings() {
        // As written out by hand before the enum (jobs/mod.rs and policy.rs, 2026-12-12).
        assert_eq!(
            *KINDS,
            [
                "resume_run",
                "download_originals",
                "free_up_space",
                "send_photos",
                "backup",
                "learn_edits",
                "rank_presets",
                "tag_photos",
                "analyze",
                "denoise",
                "denoise_full",
                "pre_edit_shoot",
                "download_model",
                "suggest",
                "suggest_shoot",
                "match_hero",
                "cull_shoot",
                "rate_shoot",
                "check_shoot",
                "render_previews",
                "compress_originals",
                "convert_edits",
            ]
        );
        assert_eq!(
            set(&MODEL_KINDS),
            set(&[
                "suggest",
                "suggest_shoot",
                "match_hero",
                "cull_shoot",
                "rank_presets",
                "tag_photos",
                "denoise",
                "denoise_full",
            ])
        );
        assert_eq!(set(&SIDE_KINDS), set(&["denoise", "denoise_full"]));
        assert_eq!(
            set(&LONG_KINDS),
            set(&["suggest_shoot", "cull_shoot", "tag_photos"])
        );
        assert_eq!(
            set(&LONG_AND_SIDE_KINDS),
            set(&[
                "suggest_shoot",
                "cull_shoot",
                "tag_photos",
                "denoise",
                "denoise_full",
            ])
        );
    }
}
