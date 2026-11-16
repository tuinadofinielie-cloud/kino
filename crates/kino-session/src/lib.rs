//! Le propriétaire unique de l'`Editor`.
//!
//! Un fil garde le projet. L'interface, le serveur MCP et les tâches de fond
//! lui envoient des requêtes par un canal, sans attendre, et reçoivent des
//! événements : chaque modification produit un nouvel instantané du projet
//! (`Arc<Project>`, partagé sans copie) et un numéro de révision. Le fil tient
//! aussi la sauvegarde automatique : un fichier de récupération écrit à
//! intervalles réguliers tant que des modifications ne sont pas enregistrées,
//! retiré à l'enregistrement et à la fermeture normale. S'il reste après un
//! plantage, [`recovery_for`] le signale à la prochaine ouverture. Une session
//! ne retire que le fichier de récupération qu'elle a écrit ou repris : ouvrir
//! un autre projet n'efface jamais la copie laissée par un plantage.

use kino_core::{Command, Editor, History, Id, Project, USER};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// L'état du projet à un instant, tel que l'interface le lit.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub project: Arc<Project>,
    /// Augmente à chaque modification (commande, annulation, rétablissement).
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    /// Des modifications ne sont pas enregistrées.
    pub dirty: bool,
    /// Fichier du projet ; `None` tant qu'il n'a jamais été enregistré.
    pub path: Option<PathBuf>,
    /// Les étapes faites et annulées, avec leur auteur.
    pub history: Arc<History>,
}

/// Ce qu'on demande au propriétaire de l'`Editor`.
#[derive(Debug)]
pub enum Request {
    /// Applique les commandes (tout ou rien, un seul undo). `tag` revient dans
    /// la réponse pour que l'appelant reconnaisse la sienne.
    Apply {
        commands: Vec<Command>,
        tag: u64,
        /// [`USER`] pour l'utilisateur, sinon le nom de l'agent.
        author: String,
    },
    Undo,
    Redo,
    /// Annule ou rétablit jusqu'à ce que ce nombre d'étapes soient faites.
    GoTo(usize),
    /// Enregistre là où le projet a été ouvert ou enregistré la dernière fois.
    Save,
    /// Enregistre ailleurs ; ce fichier devient celui du projet.
    SaveAs(PathBuf),
    /// Une demande d'un autre fil (un agent), qui attend sa réponse sur `reply`.
    /// L'interface reçoit l'instantané comme pour ses propres gestes.
    Call {
        call: Call,
        reply: Sender<Result<Vec<Id>, String>>,
    },
    /// Arrête le fil (fermeture de la session ; des poignées peuvent encore exister).
    Close,
}

/// Ce qu'une poignée peut demander.
#[derive(Debug)]
pub enum Call {
    Apply { commands: Vec<Command>, author: String },
    Undo,
    Redo,
}

/// Une poignée sur la session, pour un autre fil (le serveur des agents) : lire
/// le projet tel qu'il est, et modifier en attendant la réponse. Elle ne garde
/// pas la session ouverte : une fois celle-ci fermée, ses demandes échouent.
#[derive(Clone)]
pub struct Handle {
    requests: Sender<Request>,
    latest: Arc<Mutex<Snapshot>>,
}

impl Handle {
    /// Le dernier instantané (après la dernière modification, d'où qu'elle vienne).
    pub fn snapshot(&self) -> Snapshot {
        self.latest.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Envoie la demande et attend la réponse (au plus `timeout`).
    pub fn call(&self, call: Call, timeout: Duration) -> Result<Vec<Id>, String> {
        let (reply, answer) = mpsc::channel();
        self.requests.send(Request::Call { call, reply }).map_err(|_| "le projet a été fermé".to_string())?;
        match answer.recv_timeout(timeout) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => Err("le projet ne répond pas".into()),
            Err(RecvTimeoutError::Disconnected) => Err("le projet a été fermé".into()),
        }
    }
}

/// Ce que le propriétaire répond.
#[derive(Clone, Debug)]
pub enum Event {
    /// Le projet a changé.
    Changed(Snapshot),
    /// Commandes appliquées : identifiants créés.
    Applied {
        tag: u64,
        created: Vec<Id>,
    },
    /// Commandes refusées (le projet n'a pas changé), ou rien à annuler.
    Refused {
        tag: u64,
        message: String,
    },
    Saved {
        path: PathBuf,
    },
    SaveFailed {
        message: String,
    },
}

/// Réglages de la session.
pub struct Options {
    /// Intervalle de la sauvegarde automatique.
    pub autosave_every: Duration,
    /// Fichier de récupération d'un projet jamais enregistré (sinon : à côté
    /// du projet, voir [`recovery_path`]).
    pub untitled_recovery: Option<PathBuf>,
    /// Appelé après chaque événement envoyé (ex. demander à l'interface de se redessiner).
    pub notify: Option<Box<dyn Fn() + Send>>,
}

impl Default for Options {
    fn default() -> Options {
        Options { autosave_every: Duration::from_secs(30), untitled_recovery: None, notify: None }
    }
}

/// Le fichier de récupération d'un projet : `nom.kino.recovery`, à côté.
pub fn recovery_path(project: &Path) -> PathBuf {
    let mut name = project.as_os_str().to_owned();
    name.push(".recovery");
    PathBuf::from(name)
}

/// Un fichier de récupération plus récent que le projet : le programme s'est
/// arrêté sans enregistrer. À proposer à l'utilisateur.
pub fn recovery_for(project: &Path) -> Option<PathBuf> {
    let recovery = recovery_path(project);
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    match (modified(&recovery), modified(project)) {
        (Some(r), Some(p)) if r >= p => Some(recovery),
        (Some(_), None) => Some(recovery),
        _ => None,
    }
}

/// Côté appelant : envoyer des requêtes, lire les événements.
pub struct Session {
    requests: Option<Sender<Request>>,
    events: Receiver<Event>,
    thread: Option<JoinHandle<()>>,
    next_tag: u64,
    latest: Arc<Mutex<Snapshot>>,
}

impl Session {
    /// Une poignée pour un autre fil (voir [`Handle`]).
    pub fn handle(&self) -> Option<Handle> {
        let requests = self.requests.clone()?;
        Some(Handle { requests, latest: Arc::clone(&self.latest) })
    }

    /// Ouvre un projet existant.
    pub fn open(path: &Path, options: Options) -> io::Result<(Session, Snapshot)> {
        let editor = Editor::load(path)?;
        Ok(Session::start(editor, Some(path.to_path_buf()), false, options))
    }

    /// Reprend le fichier de récupération de `path` : le projet est celui
    /// d'avant le plantage, à enregistrer (marqué modifié).
    pub fn recover(path: &Path, options: Options) -> io::Result<(Session, Snapshot)> {
        let editor = Editor::load(&recovery_path(path))?;
        Ok(Session::start(editor, Some(path.to_path_buf()), true, options))
    }

    /// Reprend le fichier de récupération d'un projet jamais enregistré. Il
    /// devient le fichier de récupération de la session (remplacé par les
    /// sauvegardes automatiques, retiré à la fermeture).
    pub fn recover_untitled(recovery: &Path, mut options: Options) -> io::Result<(Session, Snapshot)> {
        let editor = Editor::load(recovery)?;
        options.untitled_recovery = Some(recovery.to_path_buf());
        Ok(Session::start(editor, None, true, options))
    }

    /// Un projet en mémoire ; `path` : où l'enregistrer, s'il est connu.
    pub fn new(project: Project, path: Option<PathBuf>, options: Options) -> (Session, Snapshot) {
        Session::start(Editor::new(project), path, false, options)
    }

    /// `recovered` : le projet vient du fichier de récupération (à enregistrer,
    /// et ce fichier appartient désormais à la session).
    fn start(editor: Editor, path: Option<PathBuf>, recovered: bool, options: Options) -> (Session, Snapshot) {
        let (req_tx, req_rx) = mpsc::channel();
        let (ev_tx, ev_rx) = mpsc::channel();
        let latest = Arc::new(Mutex::new(Snapshot {
            project: Arc::new(Project::new("")),
            revision: 0,
            can_undo: false,
            can_redo: false,
            dirty: false,
            path: None,
            history: Arc::default(),
        }));
        let mut owner = Owner {
            editor,
            path,
            revision: 0,
            saved_revision: if recovered { None } else { Some(0) },
            owns_recovery: recovered,
            autosaved_revision: 0,
            last_autosave: Instant::now(),
            events: ev_tx,
            options,
            latest: Arc::clone(&latest),
        };
        let first = owner.snapshot();
        *latest.lock().unwrap_or_else(|e| e.into_inner()) = first.clone();
        let thread = std::thread::Builder::new()
            .name("kino-session".into())
            .spawn(move || owner.run(req_rx))
            .expect("impossible de lancer le fil du projet");
        (Session { requests: Some(req_tx), events: ev_rx, thread: Some(thread), next_tag: 1, latest }, first)
    }

    /// Envoie une requête, sans attendre.
    pub fn send(&self, request: Request) {
        if let Some(tx) = &self.requests {
            // Le fil ne s'arrête qu'à la fermeture de la session : un échec ici
            // voudrait dire qu'il a planté, et l'événement manquant le montrera.
            let _ = tx.send(request);
        }
    }

    /// Envoie des commandes ; renvoie l'étiquette qui reviendra dans
    /// `Applied` ou `Refused`.
    pub fn apply(&mut self, commands: Vec<Command>) -> u64 {
        self.apply_as(commands, USER)
    }

    /// Comme [`Session::apply`], au nom de `author` (un agent).
    pub fn apply_as(&mut self, commands: Vec<Command>, author: &str) -> u64 {
        let tag = self.next_tag;
        self.next_tag += 1;
        self.send(Request::Apply { commands, tag, author: author.to_owned() });
        tag
    }

    /// Les événements arrivés depuis le dernier appel, sans attendre.
    pub fn poll(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// Attend le prochain événement (pour les tests et les outils en ligne de commande).
    pub fn wait(&self, timeout: Duration) -> Option<Event> {
        self.events.recv_timeout(timeout).ok()
    }

    /// Ferme la session : le fil finit ses requêtes en cours et retire le
    /// fichier de récupération (fermeture voulue, pas un plantage).
    pub fn close(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        // Des poignées gardent le canal ouvert : on demande l'arrêt.
        if let Some(requests) = self.requests.take() {
            let _ = requests.send(Request::Close);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Côté fil : l'`Editor` et ce qu'il faut pour l'enregistrer.
struct Owner {
    editor: Editor,
    path: Option<PathBuf>,
    revision: u64,
    /// Révision enregistrée ; `None` si le contenu n'a jamais été enregistré tel quel.
    saved_revision: Option<u64>,
    autosaved_revision: u64,
    /// Le fichier de récupération actuel a été écrit (ou repris) par cette
    /// session : elle seule peut le retirer.
    owns_recovery: bool,
    last_autosave: Instant,
    events: Sender<Event>,
    options: Options,
    /// Le dernier instantané, lu par les poignées.
    latest: Arc<Mutex<Snapshot>>,
}

impl Owner {
    fn run(&mut self, requests: Receiver<Request>) {
        loop {
            match requests.recv_timeout(self.options.autosave_every) {
                Ok(Request::Close) => break,
                Ok(request) => self.handle(request),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if self.last_autosave.elapsed() >= self.options.autosave_every {
                self.autosave();
            }
        }
        // Fermeture voulue : la récupération n'a plus lieu d'être.
        self.drop_recovery();
    }

    fn dirty(&self) -> bool {
        self.saved_revision != Some(self.revision)
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            project: Arc::new(self.editor.project().clone()),
            revision: self.revision,
            can_undo: self.editor.can_undo(),
            can_redo: self.editor.can_redo(),
            dirty: self.dirty(),
            path: self.path.clone(),
            history: Arc::new(self.editor.history()),
        }
    }

    fn emit(&self, events: Vec<Event>) {
        for event in &events {
            if let Event::Changed(snapshot) = event {
                *self.latest.lock().unwrap_or_else(|e| e.into_inner()) = snapshot.clone();
            }
        }
        for event in events {
            let _ = self.events.send(event);
        }
        if let Some(notify) = &self.options.notify {
            notify();
        }
    }

    fn changed(&mut self) -> Event {
        self.revision += 1;
        Event::Changed(self.snapshot())
    }

    fn handle(&mut self, request: Request) {
        let events = match request {
            Request::Apply { commands, tag, author } => match self.editor.apply_batch_as(&commands, &author) {
                Ok(created) => vec![Event::Applied { tag, created }, self.changed()],
                Err(e) => vec![Event::Refused { tag, message: e.to_string() }],
            },
            Request::Undo | Request::Redo => {
                let undo = matches!(request, Request::Undo);
                let done = if undo { self.editor.undo() } else { self.editor.redo() };
                if done {
                    vec![self.changed()]
                } else {
                    let what = if undo { "rien à annuler" } else { "rien à rétablir" };
                    vec![Event::Refused { tag: 0, message: what.into() }]
                }
            }
            Request::GoTo(done) => {
                let before = self.editor.history().done.len();
                if done == before {
                    vec![]
                } else if self.editor.go_to(done) {
                    vec![self.changed()]
                } else {
                    vec![Event::Refused { tag: 0, message: format!("étape {done} hors de l'historique") }]
                }
            }
            Request::Save => match self.path.clone() {
                Some(path) => self.save(path),
                None => vec![Event::SaveFailed { message: "choisir où enregistrer le projet".into() }],
            },
            Request::SaveAs(path) => self.save(path),
            Request::Call { call, reply } => {
                let (result, events) = match call {
                    Call::Apply { commands, author } => match self.editor.apply_batch_as(&commands, &author) {
                        Ok(created) => (Ok(created), vec![self.changed()]),
                        Err(e) => (Err(e.to_string()), vec![]),
                    },
                    Call::Undo | Call::Redo => {
                        let undo = matches!(call, Call::Undo);
                        if if undo { self.editor.undo() } else { self.editor.redo() } {
                            (Ok(vec![]), vec![self.changed()])
                        } else {
                            (Err(if undo { "rien à annuler" } else { "rien à rétablir" }.to_string()), vec![])
                        }
                    }
                };
                // L'instantané d'abord : quand l'appelant lit la réponse, le projet est à jour.
                self.emit(events);
                let _ = reply.send(result);
                return;
            }
            Request::Close => return,
        };
        self.emit(events);
    }

    fn save(&mut self, path: PathBuf) -> Vec<Event> {
        if let Err(e) = self.editor.save(&path) {
            return vec![Event::SaveFailed {
                message: format!("enregistrement de {} impossible : {e}", path.display()),
            }];
        }
        // L'ancienne récupération (autre fichier, ou projet sans nom) ne sert plus.
        self.drop_recovery();
        self.path = Some(path.clone());
        self.saved_revision = Some(self.revision);
        vec![Event::Saved { path }, Event::Changed(self.snapshot())]
    }

    /// Retire le fichier de récupération, s'il est à cette session.
    fn drop_recovery(&mut self) {
        if let (true, Some(recovery)) = (self.owns_recovery, self.recovery()) {
            let _ = std::fs::remove_file(recovery);
        }
        self.owns_recovery = false;
    }

    fn recovery(&self) -> Option<PathBuf> {
        match &self.path {
            Some(path) => Some(recovery_path(path)),
            None => self.options.untitled_recovery.clone(),
        }
    }

    /// Écrit le fichier de récupération s'il y a du nouveau depuis la dernière fois.
    fn autosave(&mut self) {
        self.last_autosave = Instant::now();
        if !self.dirty() || self.autosaved_revision == self.revision {
            return;
        }
        let Some(recovery) = self.recovery() else { return };
        // Un échec n'est pas grave (le projet reste en mémoire) : on réessaiera.
        if self.editor.save(&recovery).is_ok() {
            self.autosaved_revision = self.revision;
            self.owns_recovery = true;
        }
    }
}
