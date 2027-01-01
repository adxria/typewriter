//! The sound of a single program. PipeWire hands over a copy before it mixes the sound
//! of all programs, so nothing else can be heard in it.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    io::Cursor,
    mem,
    rc::Rc,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail};
use pipewire::{
    context::ContextRc,
    core::CoreRc,
    keys,
    loop_::Timeout,
    main_loop::MainLoopRc,
    node::{Node, NodeListener},
    properties::{PropertiesBox, properties},
    registry::{GlobalObject, RegistryRc},
    spa::{
        param::{
            ParamType,
            audio::{AudioFormat, AudioInfoRaw, MAX_CHANNELS},
        },
        pod::{Object, Pod, Value, serialize::PodSerializer},
        sys::{SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR},
        utils::{Direction, SpaTypes, dict::DictRef},
    },
    stream::{StreamFlags, StreamListener, StreamRc},
    types::ObjectType,
};

use super::program::{belongs_to, is_running};
use crate::soundtrack::{Frame, Packet, RATE, duration_of};

/// What PipeWire calls the sound that a program plays.
const PLAYBACK: &str = "Stream/Output/Audio";

/// How often this checks whether the program is still running if nothing happens.
const PAUSE: Duration = Duration::from_millis(200);

/// Packets can arrive this early or late without a gap in the sound.
const TOLERANCE: Duration = Duration::from_millis(100);

/// Listens to the program with this number, and the programs it has started, until it
/// is closed or nobody receives its sound anymore. There may be nothing while the
/// program is silent.
pub fn listen(process: u32) -> Receiver<Result<Packet>> {
    let (sender, packets) = channel();
    thread::spawn(move || {
        if let Err(error) = capture(process, &sender) {
            let _ = sender.send(Err(error));
        }
    });
    packets
}

/// Only Windows needs this.
pub fn prepare_thread() {}

/// What has happened since the last look.
enum Change {
    Appeared(GlobalObject<PropertiesBox>),
    Disappeared(u32),
}

/// Sound that some program plays.
struct Playback {
    id: u32,
    /// Its name for [`Tap::open`].
    serial: String,
    /// The connection that it belongs to.
    client: Option<u32>,
    /// The program, if the sound itself says it. This is not known at once.
    program: Rc<Cell<Option<u32>>>,
    _listener: NodeListener,
    _node: Node,
}

/// Receives a copy of the sound.
struct Tap {
    playback: u32,
    _listener: StreamListener<Clock>,
    _stream: StreamRc,
}

fn capture(process: u32, sender: &Sender<Result<Packet>>) -> Result<()> {
    let main_loop = MainLoopRc::new(None)?;
    let context = ContextRc::new(&main_loop, None)?;
    let core = context
        .connect_rc(None)
        .map_err(|error| anyhow!("could not connect to PipeWire: {error}"))?;

    let failure = Rc::new(RefCell::new(None));
    let _errors = core
        .add_listener_local()
        .error({
            let failure = failure.clone();
            move |id, _, _, message| {
                // Errors of other objects only mean that they are gone.
                if id == pipewire::core::PW_ID_CORE {
                    failure.replace(Some(message.to_owned()));
                }
            }
        })
        .register();
    let registry = core.get_registry_rc()?;
    let changes = Rc::new(RefCell::new(Vec::new()));
    let _changes = registry
        .add_listener_local()
        .global({
            let changes = changes.clone();
            move |object| {
                let is_useful = match object.type_ {
                    ObjectType::Client => true,
                    ObjectType::Node => value(object.props, &keys::MEDIA_CLASS) == Some(PLAYBACK),
                    _ => false,
                };
                if is_useful {
                    changes
                        .borrow_mut()
                        .push(Change::Appeared(object.to_owned()));
                }
            }
        })
        .global_remove({
            let changes = changes.clone();
            move |id| changes.borrow_mut().push(Change::Disappeared(id))
        })
        .register();

    let mut playbacks: Vec<Playback> = Vec::new();
    // Which program each connection belongs to.
    let mut clients: HashMap<u32, u32> = HashMap::new();
    let mut tap: Option<Tap> = None;
    while is_running(process) {
        // A silent program sends nothing, which would hide that nobody listens anymore.
        let nothing = Packet {
            time: Instant::now(),
            frames: Vec::new(),
        };
        if sender.send(Ok(nothing)).is_err() {
            break;
        }
        main_loop.loop_().iterate(Timeout::Finite(PAUSE));
        if let Some(message) = failure.take() {
            bail!("PipeWire has stopped: {message}");
        }
        for change in changes.take() {
            match change {
                Change::Appeared(object) if object.type_ == ObjectType::Client => {
                    let properties = object.props.as_ref().map(AsRef::as_ref);
                    if let Some(program) = number(properties, &keys::SEC_PID) {
                        clients.insert(object.id, program);
                    }
                }
                Change::Appeared(object) => {
                    playbacks.extend(Playback::watch(&registry, &object)?);
                }
                Change::Disappeared(id) => {
                    clients.remove(&id);
                    playbacks.retain(|playback| playback.id != id);
                    tap.take_if(|tap| tap.playback == id);
                }
            }
        }
        if tap.is_some() {
            continue;
        }
        // Several at once would be mixed up, so the oldest one counts.
        let wanted = playbacks.iter().find(|playback| {
            // Programs that use PulseAudio share a connection, so the sound comes first.
            let client = || clients.get(&playback.client?).copied();
            let program = playback.program.get().or_else(client);
            program.is_some_and(|program| belongs_to(program, process))
        });
        if let Some(playback) = wanted {
            tap = Some(Tap::open(&core, playback, sender.clone())?);
        }
    }
    Ok(())
}

impl Playback {
    fn watch(registry: &RegistryRc, object: &GlobalObject<PropertiesBox>) -> Result<Option<Self>> {
        let properties = object.props.as_ref().map(AsRef::as_ref);
        let Some(serial) = value(properties, &keys::OBJECT_SERIAL) else {
            return Ok(None);
        };
        let node: Node = registry.bind(object)?;
        let program = Rc::new(Cell::new(None));
        let listener = node
            .add_listener_local()
            .info({
                let program = program.clone();
                move |info| {
                    if let Some(number) = number(info.props(), &keys::APP_PROCESS_ID) {
                        program.set(Some(number));
                    }
                }
            })
            .register();
        Ok(Some(Self {
            id: object.id,
            serial: serial.to_owned(),
            client: number(properties, &keys::CLIENT_ID),
            program,
            _listener: listener,
            _node: node,
        }))
    }
}

impl Tap {
    fn open(core: &CoreRc, playback: &Playback, sender: Sender<Result<Packet>>) -> Result<Self> {
        let properties = properties! {
            *keys::MEDIA_TYPE => "Audio",
            *keys::MEDIA_CATEGORY => "Capture",
            *keys::MEDIA_ROLE => "Production",
            *keys::TARGET_OBJECT => playback.serial.as_str(),
            // Without these two, the microphone would be next when the game stops.
            *keys::NODE_DONT_RECONNECT => "true",
            "node.dont-fallback" => "true",
        };
        let stream = StreamRc::new(core.clone(), "typewriter", properties)?;
        let listener = stream
            .add_local_listener_with_user_data(Clock::default())
            .process(move |stream, clock| {
                while let Some(mut buffer) = stream.dequeue_buffer() {
                    let Some(data) = buffer.datas_mut().first_mut() else {
                        continue;
                    };
                    let start = data.chunk().offset() as usize;
                    let end = start + data.chunk().size() as usize;
                    let Some(bytes) = data.data().and_then(|data| data.get(start..end)) else {
                        continue;
                    };
                    let frames = to_frames(bytes);
                    let time = clock.start_of(frames.len(), Instant::now());
                    // `capture` notices when nobody receives this anymore.
                    let _ = sender.send(Ok(Packet { time, frames }));
                }
            })
            .register()?;
        let format = format()?;
        let format = Pod::from_bytes(&format).context("the format is wrong")?;
        stream.connect(
            Direction::Input,
            None,
            StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS,
            &mut [format],
        )?;
        Ok(Self {
            playback: playback.id,
            _listener: listener,
            _stream: stream,
        })
    }
}

/// Describes [`Frame`], to which PipeWire converts everything.
fn format() -> Result<Vec<u8>> {
    let mut position = [0; MAX_CHANNELS];
    position[..2].copy_from_slice(&[SPA_AUDIO_CHANNEL_FL, SPA_AUDIO_CHANNEL_FR]);
    let mut info = AudioInfoRaw::new();
    info.set_format(AudioFormat::S16LE);
    info.set_rate(RATE);
    info.set_channels(2);
    info.set_position(position);
    let object = Value::Object(Object {
        type_: SpaTypes::ObjectParamFormat.as_raw(),
        id: ParamType::EnumFormat.as_raw(),
        properties: info.into(),
    });
    let (bytes, _) = PodSerializer::serialize(Cursor::new(Vec::new()), &object)
        .map_err(|error| anyhow!("could not describe the sound: {error}"))?;
    Ok(bytes.into_inner())
}

fn to_frames(bytes: &[u8]) -> Vec<Frame> {
    let sides = bytes.as_chunks::<{ mem::size_of::<Frame>() }>().0;
    sides
        .iter()
        .map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])])
        .collect()
}

fn value<'a>(properties: Option<&'a DictRef>, key: &str) -> Option<&'a str> {
    properties?.get(key)
}

fn number(properties: Option<&DictRef>, key: &str) -> Option<u32> {
    value(properties, key)?.parse().ok()
}

/// Knows when each packet was played. They follow each other without gaps, but do not
/// arrive that regularly.
#[derive(Default)]
struct Clock {
    /// When the last packet has ended.
    end: Option<Instant>,
}

impl Clock {
    /// Returns when a packet of this length has started that arrives `now`.
    fn start_of(&mut self, frames: usize, now: Instant) -> Instant {
        let length = duration_of(frames);
        let arrived = now.checked_sub(length).unwrap_or(now);
        let end = self.end.unwrap_or(arrived);
        // One of these is zero.
        let early = end.saturating_duration_since(arrived);
        let late = arrived.saturating_duration_since(end);
        let start = if early.max(late) < TOLERANCE {
            // The clocks of the sound and the computer slowly drift apart.
            end - early / 64 + late / 64
        } else {
            arrived
        };
        self.end = Some(start + length);
        start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn irregular_packets_follow_each_other() {
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut clock = Clock::default();
        // Packets of 20 milliseconds.
        assert_eq!(clock.start_of(960, at(20)), at(0));
        for (index, late) in [(1, 9), (2, 0), (3, 15), (4, 3)] {
            let time = clock.start_of(960, at(index * 20 + 20 + late));
            let error = time.duration_since(at(index * 20));
            assert!(error < Duration::from_millis(1), "{error:?}");
        }
        // The game was silent.
        assert_eq!(clock.start_of(960, at(5000)), at(4980));
    }

    #[test]
    fn puts_the_sides_together() {
        assert_eq!(
            to_frames(&[1, 0, 0xff, 0xff, 0, 1, 2, 0]),
            [[1, -1], [256, 2]]
        );
        assert_eq!(to_frames(&[1, 0, 2]), [] as [Frame; 0]);
    }
}
