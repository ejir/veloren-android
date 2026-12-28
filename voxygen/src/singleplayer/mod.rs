use common::{clock::Clock, match_some};
use crossbeam_channel::{Receiver, Sender, TryRecvError, bounded, unbounded};
use i18n::LocalizationHandle;
use rand::seq::IteratorRandom;
use server::{
    Error as ServerError, Event, Input, Server, ServerInitStage,
    persistence::{DatabaseSettings, SqlLogMode},
    settings::server_description::ServerDescription,
};

use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::runtime::Runtime;
use tracing::{error, info, trace, warn};

mod singleplayer_world;
pub use singleplayer_world::{SingleplayerWorld, SingleplayerWorlds};

const TPS: u64 = 30;

/// Used to start and stop the background thread running the server
/// when in singleplayer mode.
pub struct Singleplayer {
    server_thread: Option<JoinHandle<()>>,
    initialized: Arc<AtomicBool>,
    stop_server_s: Sender<()>,
    pub receiver: Receiver<Result<(), ServerError>>,
    pub init_stage_receiver: Receiver<ServerInitStage>,
    // Wether the server is stopped or not
    paused: Arc<AtomicBool>,
}

impl Singleplayer {
    /// Returns wether or not the server is paused
    pub fn is_paused(&self) -> bool { self.paused.load(Ordering::SeqCst) }

    /// Pauses if true is passed and unpauses if false (Does nothing if in that
    /// state already)
    pub fn pause(&self, state: bool) { self.paused.store(state, Ordering::SeqCst); }
}

impl Drop for Singleplayer {
    fn drop(&mut self) {
        // Ignore the result
        let _ = self.stop_server_s.send(());
        // Once initialized, the server thread observes the stop signal within a
        // few ticks and drops the server (which flushes character persistence and
        // saves rtsim). Join it so process exit cannot kill it mid-flush. Avoid
        // blocking the UI indefinitely on an in-progress initial worldgen.
        if let Some(handle) = self.server_thread.take()
            && (self.initialized.load(Ordering::Acquire) || handle.is_finished())
        {
            let _ = handle.join();
        }
    }
}

#[derive(Default)]
pub enum SingleplayerState {
    #[default]
    None,
    Init(SingleplayerWorlds),
    Running(Singleplayer),
}

impl SingleplayerState {
    pub fn init() -> Self {
        let dir = common_base::userdata_dir();
        let worlds = SingleplayerWorlds::load(&dir);
        #[cfg(target_os = "android")]
        let worlds = {
            let mut worlds = worlds;
            worlds.ensure_selection();
            worlds
        };

        Self::Init(worlds)
    }

    pub fn run(
        &mut self,
        runtime: &Arc<Runtime>,
        selected_language: &String,
        i18n: &LocalizationHandle,
    ) {
        if let Self::Init(worlds) = self {
            let Some(world) = worlds.current() else {
                error!("Failed to get the current world.");
                return;
            };
            let server_data_dir = world.path.clone();

            let mut settings = server::Settings::singleplayer(&server_data_dir);
            let mut editable_settings = server::EditableSettings::singleplayer(&server_data_dir);

            let i18n = i18n.read();
            let motd = ["hud-chat-singleplayer-motd1", "hud-chat-singleplayer-motd2"]
                .iter()
                .choose(&mut rand::rng())
                .expect("Message of the day don't wanna play.");

            editable_settings.server_description.descriptions.insert(
                selected_language.to_string(),
                ServerDescription {
                    motd: i18n.get_msg(motd).to_string(),
                    rules: None,
                },
            );

            let file_opts = if let Some(gen_opts) = &world.gen_opts
                && !world.is_generated
            {
                server::FileOpts::Save(world.map_path.clone(), gen_opts.clone())
            } else {
                if !world.is_generated && world.gen_opts.is_none() {
                    world.copy_default_world();
                }
                server::FileOpts::Load(world.map_path.clone())
            };

            settings.map_file = Some(file_opts);
            settings.world_seed = world.seed;
            settings.day_length = world.day_length;
            // The singleplayer client connects over the in-process Mpsc channel.
            // Do not bind external TCP game or UDP query ports, which can conflict
            // with other instances and are unnecessary offline.
            settings.gameserver_protocols.clear();
            settings.query_address = None;

            let (stop_server_s, stop_server_r) = unbounded();

            let (server_stage_tx, server_stage_rx) = unbounded();

            // Create server

            // Relative to data_dir
            const PERSISTENCE_DB_DIR: &str = "saves";

            let database_settings = DatabaseSettings {
                db_dir: server_data_dir.join(PERSISTENCE_DB_DIR),
                sql_log_mode: SqlLogMode::Disabled, /* Voxygen doesn't take in command-line
                                                     * arguments
                                                     * so SQL logging can't be enabled for
                                                     * singleplayer without changing this line
                                                     * manually */
            };

            let paused = Arc::new(AtomicBool::new(false));
            let paused1 = Arc::clone(&paused);

            let (result_sender, result_receiver) = bounded(1);

            let builder = thread::Builder::new().name("singleplayer-server-thread".into());
            let runtime = Arc::clone(runtime);
            let initialized = Arc::new(AtomicBool::new(false));
            let initialized_in_thread = Arc::clone(&initialized);
            let thread = builder
                .spawn(move || {
                    trace!("starting singleplayer server thread");

                    let (server, init_result) = match Server::new(
                        settings,
                        editable_settings,
                        database_settings,
                        &server_data_dir,
                        &|init_stage| {
                            let _ = server_stage_tx.send(init_stage);
                        },
                        runtime,
                    ) {
                        Ok(server) => (Some(server), Ok(())),
                        Err(err) => (None, Err(err)),
                    };

                    if server.is_some() {
                        initialized_in_thread.store(true, Ordering::Release);
                    }

                    match (result_sender.send(init_result), server) {
                        (Err(e), _) => warn!(
                            ?e,
                            "Failed to send singleplayer server initialization result. Most \
                             likely the channel was closed by cancelling server creation. \
                             Stopping Server"
                        ),
                        (Ok(()), None) => (),
                        (Ok(()), Some(server)) => run_server(server, stop_server_r, paused1),
                    }

                    trace!("ending singleplayer server thread");
                })
                .unwrap();

            *self = SingleplayerState::Running(Singleplayer {
                server_thread: Some(thread),
                initialized,
                stop_server_s,
                init_stage_receiver: server_stage_rx,
                receiver: result_receiver,
                paused,
            });
        } else {
            error!("SingleplayerState::run was called, but singleplayer is already running!");
        }
    }

    pub fn as_running(&self) -> Option<&Singleplayer> {
        match_some!(self, SingleplayerState::Running(s) => s)
    }

    pub fn as_init(&self) -> Option<&SingleplayerWorlds> {
        match_some!(self, SingleplayerState::Init(s) => s)
    }

    pub fn is_running(&self) -> bool { matches!(self, SingleplayerState::Running(_)) }
}

fn run_server(mut server: Server, stop_server_r: Receiver<()>, paused: Arc<AtomicBool>) {
    info!("Starting server-cli...");

    // Set up an fps clock
    let mut clock = Clock::new(Duration::from_secs_f64(1.0 / TPS as f64));

    loop {
        // Check any event such as stopping and pausing
        match stop_server_r.try_recv() {
            Ok(()) | Err(TryRecvError::Disconnected) => {
                shutdown_server(&mut server, &mut clock);
                break;
            },
            Err(TryRecvError::Empty) => (),
        }

        // Wait for the next tick.
        clock.tick();

        // Skip updating the server if it's paused
        if paused.load(Ordering::SeqCst) && server.number_of_players() < 2 {
            continue;
        } else if server.number_of_players() > 1 {
            paused.store(false, Ordering::SeqCst);
        }

        let events = match server.tick(Input::default(), clock.game_dt()) {
            Ok(events) => events,
            Err(err) => {
                error!(?err, "Singleplayer server tick failed; shutting down");
                break;
            },
        };

        for event in events {
            match event {
                Event::ClientConnected { .. } => info!("Client connected!"),
                Event::ClientDisconnected { .. } => info!("Client disconnected!"),
                Event::Chat { entity: _, msg } => info!("[Client] {}", msg),
            }
        }

        // Clean up the server after a tick.
        server.cleanup();
    }
}

/// Disconnects all clients with persistence and ticks unpaused until they have
/// logged out and the database thread has processed the writes. Bounded so
/// leaving singleplayer cannot hang on a stuck client.
fn shutdown_server(server: &mut Server, clock: &mut Clock) {
    let started = Instant::now();
    server.disconnect_all_clients();
    while started.elapsed() < Duration::from_secs(4) {
        clock.tick();
        if let Err(err) = server.tick(Input::default(), clock.game_dt()) {
            error!(?err, "Singleplayer server shutdown tick failed");
            return;
        }
        server.cleanup();
        if server.number_of_players() == 0 && started.elapsed() >= Duration::from_millis(300) {
            return;
        }
    }
}
