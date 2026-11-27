//! Le montage à la souris : ce que chaque geste devient en commandes
//! (vérifiées en les appliquant pour de vrai), puis les gestes dans la
//! fenêtre (clic, glissé, bords, cadre, touches, dépôt depuis la bibliothèque).

mod common;

use common::{fixtures, gpu, shown};
use eframe::egui;
use egui_kittest::kittest::Queryable;
use egui_kittest::Harness;
use kino_app::i18n::Lang;
use kino_app::timeline_edit::{self as edit, Edge};
use kino_app::{theme, KinoApp};
use kino_core::*;
use kino_session::{Options, Session};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

fn secs(s: f64) -> Time {
    Time::from_secs(s)
}

/// Les identifiants du projet d'essai.
struct Ids {
    v1: Id,
    v2: Id,
    a1: Id,
    /// Couleurs unies sur V1 : 0–2 s et 3–5 s ; sur V2 : 1–2 s.
    a: Id,
    b: Id,
    c: Id,
    /// La voix (2 s) à 3 s sur A1, liée à `b`.
    voice_clip: Id,
    voice: Id,
    rush: Id,
}

fn solid(track_id: Id, start: f64, duration: f64) -> Command {
    Command::AddClip {
        track_id,
        media_id: None,
        source_sequence_id: None,
        generator: Some(Generator::Solid),
        start: secs(start),
        source_in: None,
        duration: Some(secs(duration)),
        audio_track_id: None,
    }
}

fn import(path: &std::path::Path, kind: MediaKind) -> Command {
    let info = kino_media::probe(path).unwrap();
    Command::ImportMedia {
        path: shown(path),
        kind,
        duration: info.duration,
        width: info.width,
        height: info.height,
        fps: info.fps,
        has_audio: Some(info.has_audio()),
    }
}

fn editor() -> (Editor, Ids) {
    let f = fixtures();
    let mut ed = Editor::new(Project::new("Montage"));
    let made = ed
        .apply_batch(&[
            import(&f.voice, MediaKind::Audio),
            import(&f.rush, MediaKind::Video),
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V1".into()) },
            Command::AddTrack { sequence_id: None, kind: TrackKind::Video, name: Some("V2".into()) },
            Command::AddTrack { sequence_id: None, kind: TrackKind::Audio, name: Some("A1".into()) },
        ])
        .unwrap();
    let (voice, rush, v1, v2, a1) = (made[0], made[1], made[2], made[3], made[4]);
    let a = ed.apply(solid(v1, 0.0, 2.0)).unwrap()[0];
    let b = ed.apply(solid(v1, 3.0, 2.0)).unwrap()[0];
    let c = ed.apply(solid(v2, 1.0, 1.0)).unwrap()[0];
    let voice_clip = ed
        .apply(Command::AddClip {
            track_id: a1,
            media_id: Some(voice),
            source_sequence_id: None,
            generator: None,
            start: secs(3.0),
            source_in: None,
            duration: None,
            audio_track_id: None,
        })
        .unwrap()[0];
    ed.apply(Command::LinkClips { clip_ids: vec![b, voice_clip] }).unwrap();
    (ed, Ids { v1, v2, a1, a, b, c, voice_clip, voice, rush })
}

fn start_of(ed: &Editor, id: Id) -> Time {
    ed.project().clip(id).unwrap().start
}

fn set(ids: &[Id]) -> BTreeSet<Id> {
    ids.iter().copied().collect()
}

#[test]
fn groups_follow_links() {
    let (ed, ids) = editor();
    let seq = ed.project().main();
    assert_eq!(set(&edit::group(seq, ids.b)), set(&[ids.b, ids.voice_clip]));
    assert_eq!(edit::group(seq, ids.a), [ids.a]);
    assert_eq!(edit::with_groups(seq, [ids.voice_clip, ids.c]), set(&[ids.b, ids.c, ids.voice_clip]));
}

#[test]
fn magnet_takes_the_nearest_edge_within_reach() {
    let targets = [secs(0.0), secs(2.0), secs(3.0)];
    assert_eq!(edit::snap_shift(&[secs(2.1)], &targets, secs(0.2)), Some(secs(-0.1)));
    assert_eq!(edit::snap_shift(&[secs(2.5)], &targets, secs(0.2)), None);
    // Deux bords : le plus proche gagne.
    assert_eq!(edit::snap_shift(&[secs(1.85), secs(2.95)], &targets, secs(0.2)), Some(secs(0.05)));

    let (ed, ids) = editor();
    let seq = ed.project().main();
    let moving = set(&[ids.c]);
    let targets = edit::snap_targets(seq, &moving, secs(4.4));
    // c (1–2 s) poussé de 0,97 s : son début tombe à 0,03 s de la fin de a ? Non :
    // sa fin (2,97 s) est à 0,03 s du début de b (3 s), elle s'y colle.
    let delta = edit::move_delta(seq, &moving, secs(0.97), Some((&targets, secs(0.1))));
    assert_eq!(delta, secs(1.0));
    // Sans aimant : calé sur l'image (30 i/s).
    let delta = edit::move_delta(seq, &moving, secs(0.97), None);
    assert_eq!(delta, seq.settings.fps.snap(secs(0.97)));
    // Jamais avant 0.
    assert_eq!(edit::move_delta(seq, &moving, secs(-5.0), None), secs(-1.0));
}

#[test]
fn moving_several_clips_never_bumps_into_itself() {
    let (mut ed, ids) = editor();
    // a (0–2) et b (3–5, avec sa voix) poussés de 2 s : a irait sur l'ancienne
    // place de b, il faut donc déplacer b d'abord.
    let moving = edit::with_groups(ed.project().main(), [ids.a, ids.b]);
    let commands = edit::move_commands(ed.project().main(), &moving, ids.a, secs(2.0), None);
    assert_eq!(commands.len(), 2, "un clip par groupe lié : {commands:?}");
    assert!(matches!(commands[0], Command::MoveClip { clip_id, .. } if clip_id == ids.b));
    ed.apply_batch(&commands).unwrap();
    assert_eq!(
        (start_of(&ed, ids.a), start_of(&ed, ids.b), start_of(&ed, ids.voice_clip)),
        (secs(2.0), secs(5.0), secs(5.0))
    );

    // Et retour vers la gauche : a d'abord.
    let commands = edit::move_commands(ed.project().main(), &moving, ids.b, secs(-2.0), None);
    assert!(matches!(commands[0], Command::MoveClip { clip_id, .. } if clip_id == ids.a));
    ed.apply_batch(&commands).unwrap();
    assert_eq!(start_of(&ed, ids.b), secs(3.0));
    assert!(edit::move_commands(ed.project().main(), &moving, ids.b, Time::ZERO, None).is_empty());
}

#[test]
fn a_clip_changes_track_only_to_one_of_its_kind() {
    let (mut ed, ids) = editor();
    let project = ed.project().clone();
    let seq = project.main();
    let order: Vec<usize> = kino_app::timeline::rows(seq).iter().map(|r| r.track).collect();
    let index = |id: Id| seq.tracks.iter().position(|t| t.id == id).unwrap();
    // À l'écran : V2, V1, A1. Monter V1 d'une ligne mène à V2 ; descendre, à A1 (refusé).
    assert_eq!(edit::shifted_track(seq, &order, index(ids.v1), -1), Some(index(ids.v2)));
    assert_eq!(edit::shifted_track(seq, &order, index(ids.v1), 1), None);
    assert_eq!(edit::shifted_track(seq, &order, index(ids.v1), -5), None);

    let commands = edit::move_commands(seq, &set(&[ids.a]), ids.a, secs(2.5), Some(index(ids.v2)));
    assert_eq!(commands, [Command::MoveClip { clip_id: ids.a, track_id: Some(ids.v2), start: secs(2.5) }]);
    ed.apply_batch(&commands).unwrap();
    let v2 = ed.project().main().tracks.iter().find(|t| t.id == ids.v2).unwrap();
    assert_eq!(v2.clips.iter().map(|c| c.id).collect::<Vec<_>>(), [ids.c, ids.a]);

    // Une piste verrouillée ne reçoit rien.
    ed.apply(Command::SetTrackFlags { track_id: ids.v2, muted: None, locked: Some(true) }).unwrap();
    let locked = ed.project().clone();
    assert_eq!(edit::shifted_track(locked.main(), &order, index(ids.v1), -1), None);
}

#[test]
fn trimming_stops_at_neighbours_and_at_the_source() {
    let (mut ed, ids) = editor();
    let project = ed.project().clone();
    let seq = project.main();
    let frame = seq.settings.fps.frame();
    // a (0–2) : pas avant 0, pas plus loin que le début de b à droite.
    assert_eq!(edit::trim_bounds(&project, seq, ids.a, Edge::Start), Some((Time::ZERO, secs(2.0) - frame)));
    assert_eq!(edit::trim_bounds(&project, seq, ids.a, Edge::End), Some((frame, secs(3.0))));
    // La voix (2 s de son, toute posée) ne s'allonge pas.
    assert_eq!(edit::trim_bounds(&project, seq, ids.voice_clip, Edge::End).unwrap().1, secs(5.0));
    assert_eq!(edit::trim_bounds(&project, seq, ids.voice_clip, Edge::Start).unwrap().0, secs(3.0));
    // Tiré trop loin : borné, calé sur l'image.
    assert_eq!(edit::trim_to(&project, seq, ids.a, Edge::End, secs(9.0), None), Some(secs(3.0)));
    assert_eq!(edit::trim_to(&project, seq, ids.a, Edge::End, secs(1.01), None), Some(secs(1.0)));

    ed.apply(edit::trim_command(ids.a, Edge::End, secs(3.0))).unwrap();
    assert_eq!(ed.project().clip(ids.a).unwrap().duration, secs(3.0));
    ed.apply(edit::trim_command(ids.a, Edge::Start, secs(1.0))).unwrap();
    assert_eq!(start_of(&ed, ids.a), secs(1.0));
}

#[test]
fn split_cuts_the_chosen_clips_or_everything_under_the_playhead() {
    let (mut ed, ids) = editor();
    let project = ed.project().clone();
    let seq = project.main();
    // Sans choix : tout ce qui chevauche 1,5 s (a et c).
    let commands = edit::split_commands(seq, &BTreeSet::new(), secs(1.5));
    assert_eq!(commands.len(), 2);
    // Avec un choix : lui seul ; b et sa voix, liés, ne font qu'une coupe.
    let commands = edit::split_commands(seq, &edit::with_groups(seq, [ids.b]), secs(4.0));
    assert_eq!(commands, [Command::SplitClip { clip_id: ids.b, at: secs(4.0) }]);
    ed.apply_batch(&commands).unwrap();
    let count = |ed: &Editor, track: Id| ed.project().main().tracks.iter().find(|t| t.id == track).unwrap().clips.len();
    assert_eq!((count(&ed, ids.v1), count(&ed, ids.a1)), (3, 2));
    // Rien sous la tête : rien à couper.
    assert!(edit::split_commands(ed.project().main(), &BTreeSet::new(), secs(9.0)).is_empty());
}

#[test]
fn freeze_frame_targets_the_clip_that_is_seen() {
    let (ed, ids) = editor();
    let seq = ed.project().main();
    let freeze =
        |clip_id: Id, at: f64| Command::FreezeFrame { clip_id, at: secs(at), duration: None, all_tracks: false };
    // Sans choix : le clip de la piste vidéo la plus haute (c sur V2, au-dessus de a).
    assert_eq!(edit::freeze_command(seq, &BTreeSet::new(), secs(1.5)), Some(freeze(ids.c, 1.5)));
    // Avec un choix : lui, même s'il est dessous.
    assert_eq!(edit::freeze_command(seq, &BTreeSet::from([ids.a]), secs(1.5)), Some(freeze(ids.a, 1.5)));
    // Un clip de son choisi ne se fige pas ; rien sous la tête, rien à figer.
    assert_eq!(edit::freeze_command(seq, &BTreeSet::from([ids.voice_clip]), secs(3.5)), None);
    assert_eq!(edit::freeze_command(seq, &BTreeSet::new(), secs(9.0)), None);
}

#[test]
fn delete_with_or_without_closing_the_gap() {
    let (mut ed, ids) = editor();
    let selection = edit::with_groups(ed.project().main(), [ids.a, ids.b]);
    let commands = edit::delete_commands(ed.project().main(), &selection, false);
    assert_eq!(commands.len(), 2);
    ed.apply_batch(&commands).unwrap();
    assert!(ed.project().clip(ids.a).is_none() && ed.project().clip(ids.voice_clip).is_none());
    assert!(ed.undo());

    // En refermant le trou de a : b glisse, et sa voix liée sur A1 doit le
    // suivre, donc toutes les pistes ; mais c (V2) occupe l'espace : refus.
    assert!(edit::ripple_needs_all_tracks(ed.project().main(), ids.a));
    let commands = edit::delete_commands(ed.project().main(), &set(&[ids.a]), true);
    assert!(ed.apply_batch(&commands).is_err());
    // Sans c, b et sa voix reculent ensemble.
    ed.apply(Command::RemoveClip { clip_id: ids.c }).unwrap();
    let commands = edit::delete_commands(ed.project().main(), &set(&[ids.a]), true);
    ed.apply_batch(&commands).unwrap();
    assert_eq!((start_of(&ed, ids.b), start_of(&ed, ids.voice_clip)), (secs(1.0), secs(1.0)));
    // Un clip sans lien derrière lui : sa piste seule.
    assert!(!edit::ripple_needs_all_tracks(ed.project().main(), ids.b));
}

#[test]
fn media_dropped_on_a_track_becomes_a_clip() {
    let (mut ed, ids) = editor();
    let project = ed.project().clone();
    let seq = project.main();
    let index = |id: Id| seq.tracks.iter().position(|t| t.id == id).unwrap();
    // La prise (image et son) sur V2 : son son va sur A1, lié.
    let command = edit::drop_command(&project, seq, ids.rush, index(ids.v2), secs(6.01)).unwrap();
    assert!(
        matches!(&command, Command::AddClip { audio_track_id: Some(a), start, .. } if *a == ids.a1 && *start == secs(6.0))
    );
    let made = ed.apply(command).unwrap();
    assert_eq!(made.len(), 2);
    assert_eq!(ed.project().clip(made[0]).unwrap().duration, edit::drop_duration(&project, ids.rush));
    // Un son ne va pas sur une piste vidéo.
    assert!(edit::drop_command(&project, seq, ids.voice, index(ids.v1), Time::ZERO).is_none());
    assert_eq!(
        edit::add_track_command(seq, TrackKind::Video),
        Command::AddTrack { sequence_id: Some(seq.id), kind: TrackKind::Video, name: Some("V3".into()) }
    );
}

// ---- Dans la fenêtre ----

fn harness(project: Project) -> Harness<'static, KinoApp> {
    let (session, snapshot) = Session::new(project, None, Options::default());
    let app = KinoApp::new(session, snapshot, gpu(), None, Lang::Fr).with_gpu_label("carte de test");
    let (instance, adapter, device, queue) = gpu().handles();
    let mut harness = Harness::builder()
        .with_size([1280.0, 800.0])
        .wgpu_setup(egui_wgpu::WgpuSetup::Existing(egui_wgpu::WgpuSetupExisting { instance, adapter, device, queue }))
        .with_context_setup(theme::apply)
        .build_ui_state(|ui, app: &mut KinoApp| app.show(ui), app);
    // Positions exactes : pas d'aimant sauf si le test le demande.
    harness.state_mut().timeline_mut().magnet = false;
    settle(&mut harness);
    harness
}

fn settle(harness: &mut Harness<'_, KinoApp>) {
    for _ in 0..4 {
        harness.step();
    }
}

fn until(harness: &mut Harness<'_, KinoApp>, what: &str, done: impl Fn(&KinoApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !done(harness.state()) {
        assert!(Instant::now() < deadline, "en attente : {what}");
        std::thread::sleep(Duration::from_millis(10));
        harness.step();
    }
}

fn revision(harness: &Harness<'_, KinoApp>) -> u64 {
    harness.state().snapshot().revision
}

fn clip_rect(harness: &Harness<'_, KinoApp>, id: Id) -> egui::Rect {
    harness.state().timeline().clip_rect(id).expect("clip absent de l'écran")
}

/// Glisse la souris de `from` à `to` en quelques pas, bouton enfoncé.
fn drag(harness: &mut Harness<'_, KinoApp>, from: egui::Pos2, to: egui::Pos2) {
    harness.hover_at(from);
    settle(harness);
    harness.drag_at(from);
    settle(harness);
    for i in 1..=4 {
        harness.hover_at(from + (to - from) * (i as f32 / 4.0));
        settle(harness);
    }
    // Lâché sans retirer le curseur (`drop_at` le retire dans la même image,
    // et plus rien ne serait sous la souris au moment du lâcher).
    harness.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    settle(harness);
}

fn click(harness: &mut Harness<'_, KinoApp>, at: egui::Pos2, modifiers: egui::Modifiers) {
    harness.hover_at(at);
    settle(harness);
    harness.event(egui::Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers });
    }
    harness.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    settle(harness);
}

#[test]
fn clicks_choose_clips_with_their_links() {
    let (ed, ids) = editor();
    let mut harness = harness(ed.project().clone());
    let at = clip_rect(&harness, ids.b).center();
    click(&mut harness, at, egui::Modifiers::NONE);
    assert_eq!(*harness.state().timeline().selection(), set(&[ids.b, ids.voice_clip]));
    let at = clip_rect(&harness, ids.c).center();
    click(&mut harness, at, egui::Modifiers::COMMAND);
    assert_eq!(*harness.state().timeline().selection(), set(&[ids.b, ids.c, ids.voice_clip]));
    let at = clip_rect(&harness, ids.b).center();
    click(&mut harness, at, egui::Modifiers::COMMAND);
    assert_eq!(*harness.state().timeline().selection(), set(&[ids.c]));
    // Un clic dans le vide de la piste vide le choix.
    let empty = clip_rect(&harness, ids.c).center() + egui::vec2(300.0, 0.0);
    click(&mut harness, empty, egui::Modifiers::NONE);
    assert!(harness.state().timeline().selection().is_empty());

    // Le cadre choisit ce qu'il touche.
    let (ra, rc) = (clip_rect(&harness, ids.a), clip_rect(&harness, ids.c));
    let empty_start = egui::pos2(rc.right() + 4.0, rc.center().y);
    drag(&mut harness, empty_start, egui::pos2(ra.center().x, ra.center().y));
    assert_eq!(*harness.state().timeline().selection(), set(&[ids.a, ids.c]));
}

#[test]
fn dragging_moves_trims_and_changes_track() {
    let (ed, ids) = editor();
    let mut harness = harness(ed.project().clone());
    let px = harness.state().timeline().view.px_per_sec;

    // b glissé d'une seconde vers la droite : sa voix suit.
    let center = clip_rect(&harness, ids.b).center();
    drag(&mut harness, center, center + egui::vec2(px, 0.0));
    until(&mut harness, "déplacement", |app| app.snapshot().revision == 1);
    let project = harness.state().snapshot().project.clone();
    assert_eq!(
        (project.clip(ids.b).unwrap().start, project.clip(ids.voice_clip).unwrap().start),
        (secs(4.0), secs(4.0))
    );

    // Le bord droit de a tiré d'une demi-seconde : a dure 2,5 s.
    let edge = clip_rect(&harness, ids.a).right_center() - egui::vec2(2.0, 0.0);
    drag(&mut harness, edge, edge + egui::vec2(px * 0.5, 0.0));
    until(&mut harness, "rognage", |app| app.snapshot().revision == 2);
    assert_eq!(harness.state().snapshot().project.clip(ids.a).unwrap().duration, secs(2.5));

    // c monté de V2… vers le bas, sur V1 (entre a et b, libre de 2,5 à 4 s).
    let rc = clip_rect(&harness, ids.c);
    let lane_v1 = harness.state().timeline().lane_rect(harness.state().snapshot().project.main(), ids.v1).unwrap();
    let to = egui::pos2(rc.center().x + px * 2.0, lane_v1.center().y);
    drag(&mut harness, rc.center(), to);
    until(&mut harness, "changement de piste", |app| app.snapshot().revision == 3);
    let project = harness.state().snapshot().project.clone();
    let v1 = project.main().tracks.iter().find(|t| t.id == ids.v1).unwrap();
    assert!(v1.clips.iter().any(|c| c.id == ids.c && c.start == secs(3.0)), "{:?}", v1.clips);

    // Un déplacement impossible (sur a) est refusé : rien ne change, le message s'affiche.
    let rc = clip_rect(&harness, ids.c);
    drag(&mut harness, rc.center(), rc.center() - egui::vec2(px * 2.5, 0.0));
    until(&mut harness, "refus", |app| app.snapshot().revision == 3 && app.message().is_some());
}

#[test]
fn keys_split_delete_and_ripple() {
    let (ed, ids) = editor();
    let mut harness = harness(ed.project().clone());
    // Ctrl+B à 1,5 s sans choix : a et c sont coupés, en un seul pas.
    harness.state_mut().viewer_mut().playhead = secs(1.5);
    settle(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
    until(&mut harness, "coupe", |app| app.snapshot().revision == 1);
    let clips = |app: &KinoApp| app.snapshot().project.main().tracks.iter().map(|t| t.clips.len()).sum::<usize>();
    assert_eq!(clips(harness.state()), 6);

    // Suppr sur b (et sa voix).
    settle(&mut harness);
    let at = clip_rect(&harness, ids.b).center();
    click(&mut harness, at, egui::Modifiers::NONE);
    harness.key_press(egui::Key::Delete);
    until(&mut harness, "suppression", |app| app.snapshot().revision == 2);
    assert_eq!(clips(harness.state()), 4);

    // Maj+Suppr sur la première moitié de a : la seconde moitié recule à 0.
    settle(&mut harness);
    let at = clip_rect(&harness, ids.a).center();
    click(&mut harness, at, egui::Modifiers::NONE);
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Delete);
    until(&mut harness, "suppression avec fermeture", |app| app.snapshot().revision == 3);
    let v1 = harness.state().snapshot().project.main().tracks.iter().find(|t| t.id == ids.v1).unwrap().clone();
    assert_eq!(v1.clips.len(), 1);
    assert_eq!(v1.clips[0].start, Time::ZERO);
}

#[test]
fn track_buttons_and_media_dropped_from_the_library() {
    let (ed, ids) = editor();
    let mut harness = harness(ed.project().clone());
    harness.get_by_label("+ Vidéo").click();
    until(&mut harness, "piste ajoutée", |app| app.snapshot().project.main().tracks.len() == 4);
    let new = harness.state().snapshot().project.main().tracks.last().unwrap().clone();
    assert_eq!((new.name.as_str(), new.kind), ("V3", TrackKind::Video));

    // Le bouton « muet » de A1, puis le verrou.
    settle(&mut harness);
    let lane = harness.state().timeline().lane_rect(harness.state().snapshot().project.main(), ids.a1).unwrap();
    let lock = egui::pos2(lane.left() - 15.0, lane.top() + 14.0);
    let mute = lock - egui::vec2(22.0, 0.0);
    click(&mut harness, mute, egui::Modifiers::NONE);
    until(&mut harness, "muet", |app| app.snapshot().revision == 2);
    click(&mut harness, lock, egui::Modifiers::NONE);
    until(&mut harness, "verrou", |app| app.snapshot().revision == 3);
    let a1 = harness.state().snapshot().project.main().tracks.iter().find(|t| t.id == ids.a1).unwrap().clone();
    assert!(a1.muted && a1.locked);

    // La prise glissée de la bibliothèque sur V3, à 1 s (son sur A1 verrouillée : image seule).
    settle(&mut harness);
    let lane = harness.state().timeline().lane_rect(harness.state().snapshot().project.main(), new.id).unwrap();
    let view = harness.state().timeline().view;
    let at = egui::pos2(lane.left() + view.x(secs(1.0)), lane.center().y);
    let row = harness.get_by_label("prise.mp4").rect().center();
    drag(&mut harness, row, at);
    until(&mut harness, "dépôt", |app| app.snapshot().revision == 4);
    let project = harness.state().snapshot().project.clone();
    let v3 = project.main().tracks.iter().find(|t| t.id == new.id).unwrap();
    assert_eq!(v3.clips.len(), 1);
    assert!((v3.clips[0].start.as_secs() - 1.0).abs() < 0.05);
    assert_eq!(v3.clips[0].source, Source::Media(ids.rush));

    // La voix lâchée sur une piste vidéo : refusée avec un message.
    let row = harness.get_by_label("voix.wav").rect().center();
    drag(&mut harness, row, at);
    assert_eq!(revision(&harness), 4);
    assert!(harness.state().message().is_some_and(|m| m.contains("ne va pas")));
}

#[test]
fn the_drag_preview_shows_where_clips_go() {
    let (ed, ids) = editor();
    let mut harness = harness(ed.project().clone());
    harness.state_mut().timeline_mut().magnet = true;
    // Les vignettes et formes d'onde arrivent de leur fil : l'image doit les attendre.
    let (rush, voice) = (shown(&fixtures().rush), shown(&fixtures().voice));
    until(&mut harness, "vignettes", |app| app.library().has_thumb(&rush) && app.library().waveform(&voice).is_some());
    // Et l'image de la visionneuse aussi (lente quand toute la suite tourne).
    until(&mut harness, "image de la visionneuse", |app| {
        app.viewer().shown().is_some_and(|s| s.job.at == app.viewer().playhead)
    });
    let px = harness.state().timeline().view.px_per_sec;
    // a choisi, puis c glissé (sans touche) : c seul est choisi et se déplace.
    let at = clip_rect(&harness, ids.a).center();
    click(&mut harness, at, egui::Modifiers::NONE);
    let from = clip_rect(&harness, ids.c).center();
    let to = from + egui::vec2(px * 2.5, 0.0);
    harness.hover_at(from);
    settle(&mut harness);
    harness.drag_at(from);
    settle(&mut harness);
    for i in 1..=4 {
        harness.hover_at(from + (to - from) * (i as f32 / 4.0));
        settle(&mut harness);
    }
    assert!(harness.state().timeline().busy());
    assert_eq!(*harness.state().timeline().selection(), set(&[ids.c]));
    harness.snapshot_options(
        "montage",
        // Vignettes vidéo : jusqu'à 4 000 pixels varient d'une machine à l'autre (voir `snapshot_options`).
        &common::snapshot_options().max_failed_pixels(5000),
    );
    // Échap : le geste est abandonné, rien n'est envoyé.
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    assert!(!harness.state().timeline().busy());
    harness.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    settle(&mut harness);
    std::thread::sleep(Duration::from_millis(100));
    settle(&mut harness);
    assert_eq!(revision(&harness), 0);
}
