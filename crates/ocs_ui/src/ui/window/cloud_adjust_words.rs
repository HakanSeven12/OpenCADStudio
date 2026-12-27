//! What the Adjust Point Clouds window says, in the user's language.

use crate::modules::civil::cloud_adjust::report::round;
use crate::modules::civil::cloud_adjust::run::Outcome;
use crate::modules::civil::cloud_adjust::settings::{Own, Setting};
use crate::modules::civil::cloud_adjust::{Care, PairWord};
use crate::modules::civil::cloud_align::run::Stage;
use crate::ui::window::cloud_align::words::{degrees, length, loose_text, percent, reason_text, setting_text as fit_setting_text, stage_text as align_stage_text};
use ocs_cloud_align::adjust::{NoAdjustment, PairRefusal, PairState, PairUse};

fn turn(radians: f64) -> String {
    degrees(radians, 4)
}

/// Nothing in place of what would be shown as "-0.0".
fn shown(value: f64, least: f64) -> f64 {
    if value.abs() < least { 0.0 } else { value }
}

pub fn stage_text(stage: Stage) -> String {
    match stage {
        Stage::Fitting => crate::tr!("cloud-adjust", "stage-adjusting"),
        other => align_stage_text(other),
    }
}

pub fn nothing_text(why: NoAdjustment) -> String {
    match why {
        NoAdjustment::NothingMoves => crate::tr!("cloud-adjust", "nothing-moves"),
        NoAdjustment::NothingFixed => crate::tr!("cloud-adjust", "nothing-fixed"),
        NoAdjustment::NoLinks => crate::tr!("cloud-adjust", "no-links"),
        NoAdjustment::NoSolution => crate::tr!("cloud-adjust", "no-solution"),
    }
}

pub fn heading_text(care: Care) -> String {
    match care {
        Care::Bad => crate::tr!("cloud-adjust", "bad"),
        Care::Look => crate::tr!("cloud-adjust", "look"),
        _ => crate::tr!("cloud-adjust", "good"),
    }
}

pub fn pair_name(o: &Outcome, pair: &PairState) -> String {
    format!("{} – {}", o.name(pair.a), o.name(pair.b))
}

/// What is likely to be wrong, and what was not looked at.
pub fn remarks(o: &Outcome) -> Vec<String> {
    let a = &o.adjusted;
    let mut out = Vec::new();
    let clouds = |list: &[usize]| list.iter().map(|s| o.name(*s)).collect::<Vec<_>>().join(", ");
    let pairs: Vec<String> = a.suspects.pairs.iter().map(|p| pair_name(o, &a.pairs[*p])).collect();
    match pairs.as_slice() {
        [] => {}
        [one] => out.push(crate::tr!("cloud-adjust", "suspect-pair", name = one.clone())),
        many => out.push(crate::tr!("cloud-adjust", "suspect-pairs", names = many.join("; "))),
    }
    if !a.suspects.marks.is_empty() {
        let names = a.suspects.marks.iter().map(|m| o.job.targets[*m].name.clone()).collect::<Vec<_>>().join(", ");
        out.push(crate::tr!("cloud-adjust", "suspect-targets", names = names));
    }
    if !a.suspects.stations.is_empty() {
        out.push(crate::tr!("cloud-adjust", "suspect-clouds", names = clouds(&a.suspects.stations)));
    }
    if !a.suspects.inside.is_empty() {
        out.push(crate::tr!("cloud-adjust", "suspect-inside", names = clouds(&a.suspects.inside)));
    }
    if let Some(spread) = a.spread.filter(|s| *s > 1.5) {
        out.push(crate::tr!("cloud-adjust", "spread", times = format!("{spread:.1}")));
    }
    let which = |odd: &dyn Fn(usize) -> bool| (0..a.stations.len()).filter(|s| odd(*s)).collect::<Vec<_>>();
    let unchecked = which(&|s| a.stations[s].held && !a.stations[s].checked);
    if !unchecked.is_empty() {
        out.push(crate::tr!("cloud-adjust", "unchecked-clouds", names = clouds(&unchecked)));
    }
    let loose = which(&|s| !a.stations[s].loose.is_empty());
    if !loose.is_empty() {
        out.push(crate::tr!("cloud-adjust", "loose-clouds", names = clouds(&loose)));
    }
    if !o.job.look_elsewhere {
        out.push(crate::tr!("cloud-adjust", "not-looked-elsewhere"));
    }
    out
}

/// How far a cloud goes, and how well it is known then.
pub fn cloud_lines(o: &Outcome, station: usize) -> Vec<String> {
    let state = &o.adjusted.stations[station];
    if o.job.members[station].body.is_none() {
        return vec![crate::tr!("cloud-adjust", "stays")];
    }
    if !state.held {
        return vec![crate::tr!("cloud-adjust", "cloud-hangs")];
    }
    let mut out = vec![crate::tr!("cloud-adjust", "cloud-moves", moved = length(state.moved), turned = turn(state.turn.norm()))];
    if let Some(known) = &state.accuracy {
        let [east, north, height] = known.shift.map(|v| length(v.max(0.0001)));
        let heading = turn(known.turn[2].max(1e-6));
        out.push(crate::tr!("cloud-adjust", "cloud-known", east = east, north = north, height = height, heading = heading));
    }
    if !state.checked {
        out.push(crate::tr!("cloud-adjust", "cloud-not-checked"));
    }
    out.extend(state.loose.iter().map(loose_text));
    out
}

pub fn pair_word(word: PairWord) -> String {
    match word {
        PairWord::LeftOut => crate::tr!("cloud-adjust", "pair-left-out"),
        PairWord::Disagrees => crate::tr!("cloud-adjust", "pair-disagrees"),
        PairWord::ShouldFit => crate::tr!("cloud-adjust", "pair-should-fit"),
        PairWord::NoLink => crate::tr!("cloud-adjust", "pair-no-link"),
        PairWord::HangsLoose => crate::tr!("cloud-adjust", "pair-hangs"),
        PairWord::Elsewhere(away) => crate::tr!("cloud-adjust", "pair-elsewhere", away = length(away)),
        PairWord::Several(count) => crate::tr!("cloud-adjust", "pair-several", count = count as i64),
        PairWord::Loose => crate::tr!("cloud-adjust", "pair-loose"),
        PairWord::Weak => crate::tr!("cloud-adjust", "pair-weak"),
        PairWord::Unchecked => crate::tr!("cloud-adjust", "pair-unchecked"),
        PairWord::Good => crate::tr!("cloud-adjust", "pair-good"),
    }
}

/// The word for a pair, how far it is apart, and what its points say.
pub fn pair_lines(o: &Outcome, pair: &PairState) -> Vec<String> {
    let fit = &o.fits[pair.fit];
    let mut first = pair_word(o.pair_word(pair));
    if pair.role == PairUse::Inside && o.job.members[pair.a].body.is_some() {
        first = format!("{first}, {}", crate::tr!("cloud-adjust", "pair-in-group"));
    }
    let mut out = Vec::new();
    match &fit.outcome {
        Ok(link) => {
            first = format!("{first}. {}", crate::tr!("cloud-adjust", "pair-apart", before = length(pair.before), after = length(pair.after)));
            out.extend(link.loose.iter().map(loose_text));
        }
        Err(PairRefusal::Fit(reason)) if pair.should_have_fitted => out.push(reason_text(reason)),
        Err(PairRefusal::StillMoving { moved, turned }) => {
            out.push(crate::tr!("cloud-align", "still-moving", moved = length(*moved), turned = turn(*turned)));
        }
        Err(PairRefusal::Fit(_)) => {}
    }
    if let Some(misfit) = &pair.misfit {
        first = format!("{first}; {}", crate::tr!("cloud-adjust", "pair-misses", miss = length(misfit.rms), overlap = percent(misfit.overlap_share, 0)));
    }
    out.insert(0, first);
    out
}

pub fn loop_line(o: &Outcome, k: usize) -> String {
    let l = &o.adjusted.loops[k];
    let names: Vec<&str> = round(o, &l.pairs).into_iter().map(|s| o.name(s)).collect();
    let closes = crate::tr!("cloud-adjust", "loop-closes", closure = format!("{}, {}", length(l.shift.norm()), turn(shown(l.turn.z, 8e-7))));
    let line = format!("{}: {closes}", names.join(" – "));
    if l.loose { format!("{line} {}", crate::tr!("cloud-adjust", "loop-loose")) } else { line }
}

pub fn target_line(o: &Outcome, k: usize) -> String {
    let m = &o.adjusted.marks[k];
    let [east, north, height] = m.after.to_array().map(|v| length(shown(v, 5e-5)));
    let misses = crate::tr!("cloud-adjust", "target-misses", east = east, north = north, height = height, before = length(m.before.norm()));
    format!("{}: {misses}", o.job.targets[k].name)
}

pub fn setting_text(setting: Setting) -> String {
    let own = match setting {
        Setting::Fit(fit) => return fit_setting_text(fit),
        Setting::Own(own) => own,
    };
    match own {
        Own::Disagrees => crate::tr!("cloud-adjust", "set-disagrees"),
        Own::GroupDisagrees => crate::tr!("cloud-adjust", "set-group-disagrees"),
        Own::DisagreesTimes => crate::tr!("cloud-adjust", "set-disagrees-times"),
        Own::LeastLink => crate::tr!("cloud-adjust", "set-least-link"),
        Own::TargetAccuracy => crate::tr!("cloud-adjust", "set-target-accuracy"),
        Own::WeakOverlap => crate::tr!("cloud-adjust", "set-weak-overlap"),
        Own::OverlapsWell => crate::tr!("cloud-adjust", "set-overlaps-well"),
        Own::WideStart => crate::tr!("cloud-adjust", "set-wide-start"),
        Own::WideStep => crate::tr!("cloud-adjust", "set-wide-step"),
        Own::OverlapSample => crate::tr!("cloud-adjust", "set-overlap-sample"),
        Own::Rounds => crate::tr!("cloud-adjust", "set-rounds"),
    }
}
