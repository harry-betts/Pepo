use super::World;
use pumpkin_protocol::java::client::play::{CGameEvent, GameEvent};
use rand::RngExt;

// Weather timing constants
const RAIN_DELAY_MIN: i32 = 12_000;
const RAIN_DELAY_MAX: i32 = 180_000;
const RAIN_DURATION_MIN: i32 = 12_000;
const RAIN_DURATION_MAX: i32 = 24_000;
const THUNDER_DELAY_MIN: i32 = 12_000;
const THUNDER_DELAY_MAX: i32 = 180_000;
const THUNDER_DURATION_MIN: i32 = 3_600;
const THUNDER_DURATION_MAX: i32 = 15_600;

const WEATHER_TRANSITION_SPEED: f32 = 0.01;

/// Vanilla `WeatherData`: the flags and timers of the weather.
///
/// There is one per server (the overworld holds it, see
/// `World::with_weather_data`) and every dimension that can have weather advances it; the smoothed levels below are per dimension.
#[derive(Clone, Default)]
pub struct WeatherData {
    pub clear_weather_time: i32,
    pub raining: bool,
    pub rain_time: i32,
    pub thundering: bool,
    pub thunder_time: i32,
}

impl WeatherData {
    /// Vanilla `MinecraftServer.setWeatherParameters`: only flips the flags; `START/STOP_RAINING` follow from `rainLevel` crossing
    /// 0.2 in `Weather::tick_weather`.
    pub const fn set_weather_parameters(
        &mut self,
        clear_time: i32,
        rain_time: i32,
        raining: bool,
        thundering: bool,
    ) {
        self.clear_weather_time = clear_time;
        self.rain_time = rain_time;
        self.thunder_time = rain_time;
        self.raining = raining;
        self.thundering = thundering;
    }

    /// Vanilla `ServerLevel.resetWeatherCycle`.
    pub const fn reset_weather_cycle(&mut self) {
        self.rain_time = 0;
        self.raining = false;
        self.thunder_time = 0;
        self.thundering = false;
    }

    fn advance_weather_cycle(&mut self) {
        // Removed async since there are no await calls
        if self.clear_weather_time > 0 {
            self.clear_weather_time -= 1;
            self.thunder_time = i32::from(!self.thundering);
            self.rain_time = i32::from(!self.raining);
            self.thundering = false;
            self.raining = false;
        } else {
            // Handle thunder timing
            if self.thunder_time > 0 {
                self.thunder_time -= 1;
                if self.thunder_time == 0 {
                    self.thundering = !self.thundering;
                }
            } else if self.thundering {
                self.thunder_time =
                    rand::rng().random_range(THUNDER_DURATION_MIN..=THUNDER_DURATION_MAX);
            } else {
                self.thunder_time = rand::rng().random_range(THUNDER_DELAY_MIN..=THUNDER_DELAY_MAX);
            }

            // Handle rain timing
            if self.rain_time > 0 {
                self.rain_time -= 1;
                if self.rain_time == 0 {
                    self.raining = !self.raining;
                }
            } else if self.raining {
                self.rain_time = rand::rng().random_range(RAIN_DURATION_MIN..=RAIN_DURATION_MAX);
            } else {
                self.rain_time = rand::rng().random_range(RAIN_DELAY_MIN..=RAIN_DELAY_MAX);
            }
        }
    }
}

pub struct Weather {
    pub rain_level: f32,
    pub old_rain_level: f32,
    pub thunder_level: f32,
    pub old_thunder_level: f32,

    pub weather_cycle_enabled: bool,
}

impl Default for Weather {
    fn default() -> Self {
        Self::new()
    }
}

impl Weather {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            rain_level: 0.0,
            old_rain_level: 0.0,
            thunder_level: 0.0,
            old_thunder_level: 0.0,
            weather_cycle_enabled: true,
        }
    }

    /// Vanilla `Level.isRaining()`: the smoothed rain level, not the raw flag.
    #[must_use]
    pub fn is_raining_level(&self) -> bool {
        self.rain_level > 0.2
    }

    /// Vanilla `Level.isThundering()`: `thunderLevel * rainLevel > 0.9` (the smoothed levels, not the raw flag).
    #[must_use]
    pub fn is_thundering_level(&self) -> bool {
        self.thunder_level * self.rain_level > 0.9
    }

    /// Vanilla `ServerLevel.advanceWeatherCycle` (only called for dimensions that can have weather).
    pub fn tick_weather(&mut self, world: &World, data: &mut WeatherData, advance_cycle: bool) {
        let was_raining = self.is_raining_level();
        if advance_cycle {
            data.advance_weather_cycle();
        }
        let (raining, thundering) = (data.raining, data.thundering);

        // Update visual transitions
        self.old_rain_level = self.rain_level;
        self.old_thunder_level = self.thunder_level;

        if raining {
            self.rain_level += WEATHER_TRANSITION_SPEED;
        } else {
            self.rain_level -= WEATHER_TRANSITION_SPEED;
        }
        self.rain_level = self.rain_level.clamp(0.0, 1.0);

        if thundering {
            self.thunder_level += WEATHER_TRANSITION_SPEED;
        } else {
            self.thunder_level -= WEATHER_TRANSITION_SPEED;
        }
        self.thunder_level = self.thunder_level.clamp(0.0, 1.0);

        if self.old_rain_level != self.rain_level {
            world.broadcast_packet_all(&CGameEvent::new(
                GameEvent::RainLevelChange,
                self.rain_level,
            ));
        }
        if self.old_thunder_level != self.thunder_level {
            world.broadcast_packet_all(&CGameEvent::new(
                GameEvent::ThunderLevelChange,
                self.thunder_level,
            ));
        }

        let now_raining = self.is_raining_level();
        if was_raining != now_raining {
            // Vanilla sends the four crossing packets to every player of the server (`PlayerList.broadcastAll(packet)`), the level
            // changes of the ticks before only to the players of the dimension.
            let everywhere = |packet: &CGameEvent| match world.server.upgrade() {
                Some(server) => server.broadcast_packet_all(packet),
                None => world.broadcast_packet_all(packet),
            };
            if was_raining {
                everywhere(&CGameEvent::new(GameEvent::EndRaining, 0.0));
            } else {
                everywhere(&CGameEvent::new(GameEvent::BeginRaining, 0.0));
            }
            everywhere(&CGameEvent::new(
                GameEvent::RainLevelChange,
                self.rain_level,
            ));
            everywhere(&CGameEvent::new(
                GameEvent::ThunderLevelChange,
                self.thunder_level,
            ));
        }
    }
}

impl Clone for Weather {
    fn clone(&self) -> Self {
        Self {
            rain_level: self.rain_level,
            old_rain_level: self.old_rain_level,
            thunder_level: self.thunder_level,
            old_thunder_level: self.old_thunder_level,
            weather_cycle_enabled: self.weather_cycle_enabled,
        }
    }
}
