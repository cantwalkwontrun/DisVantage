//! Offline solar position, using UTC so neither DST nor a local date rollover
//! requires special handling. https://gml.noaa.gov/grad/solcalc/solareqns.PDF
use crate::model::RiverLocation;
use windows_sys::Win32::{
    Foundation::SYSTEMTIME,
    System::{
        SystemInformation::{GetLocalTime, GetSystemTime},
        Time::{
            DYNAMIC_TIME_ZONE_INFORMATION, GetDynamicTimeZoneInformation, TIME_ZONE_ID_INVALID,
        },
    },
};
mod zones;

fn reference(key: &str) -> Option<(&'static str, RiverLocation)> {
    zones::ZONES
        .iter()
        .find(|row| row.0.eq_ignore_ascii_case(key))
        .map(|&(_, city, latitude, longitude)| {
            (
                city,
                RiverLocation {
                    latitude,
                    longitude,
                },
            )
        })
}

fn windows_reference() -> Option<(&'static str, RiverLocation)> {
    let mut zone = DYNAMIC_TIME_ZONE_INFORMATION::default();
    // SAFETY: the API writes into this valid, owned structure.
    if unsafe { GetDynamicTimeZoneInformation(&mut zone) } == TIME_ZONE_ID_INVALID {
        return None;
    }
    let key = zone.TimeZoneKeyName.split(|&unit| unit == 0).next()?;
    reference(&String::from_utf16_lossy(key))
}

fn clock_night(hour: u16) -> bool {
    !(6..18).contains(&hour)
}

#[derive(Clone, Copy)]
pub(super) struct Sky {
    pub dark: bool,
    pub progress: f32,
    // Illuminated percentage. Positive lights the right limb.
    pub moon: i8,
}

#[derive(Default)]
pub(super) struct Sun {
    last: Option<(Option<RiverLocation>, [u16; 5], Sky)>,
    pub(super) zone: Option<(&'static str, RiverLocation)>,
}

impl Sun {
    pub(super) fn sky(&mut self, location: Option<RiverLocation>) -> Sky {
        let mut utc = SYSTEMTIME::default();
        // SAFETY: GetSystemTime writes a complete UTC time to this valid buffer.
        unsafe { GetSystemTime(&mut utc) };
        let stamp = [utc.wYear, utc.wMonth, utc.wDay, utc.wHour, utc.wMinute];
        if let Some((place, minute, position)) = self.last
            && place == location
            && minute == stamp
        {
            return position;
        }
        // Recheck the system zone once a minute while visible, including
        // after a move. Never save the derived city in the user's profile.
        self.zone = windows_reference();
        let position = if let Some(place) = location.or(self.zone.map(|(_, place)| place)) {
            sky(place, stamp)
        } else {
            let mut local = SYSTEMTIME::default();
            // SAFETY: GetLocalTime initialises the supplied SYSTEMTIME.
            unsafe { GetLocalTime(&mut local) };
            Sky {
                moon: moon(stamp, false),
                dark: clock_night(local.wHour),
                progress: (f32::from(local.wHour * 60 + local.wMinute) + 360.) % 720. / 720.,
            }
        };
        self.last = Some((location, stamp, position));
        position
    }
}

#[cfg(test)]
fn is_night(location: RiverLocation, stamp: [u16; 5]) -> bool {
    sky(location, stamp).dark
}

// Approximate apparent elongation using the main periodic longitude
// terms from Meeus, Astronomical Algorithms (chapters 25 and 47).
// UTC days from J2000 are sufficient for a nine-pixel disc.
fn moon([year, month, day, hour, minute]: [u16; 5], southern: bool) -> i8 {
    let a = (14 - i32::from(month)) / 12;
    let y = i32::from(year) + 4800 - a;
    let m = i32::from(month) + 12 * a - 3;
    let jdn = i32::from(day) + (153 * m + 2) / 5 + 365 * y + y / 4 - y / 100 + y / 400 - 32045;
    let days = f64::from(jdn - 2451545) - 0.5 + f64::from(hour * 60 + minute) / 1440.;
    let d = (297.850192 + 12.19074912 * days).to_radians();
    let sun = (357.529109 + 0.98560028 * days).to_radians();
    let lunar = (134.963396 + 13.06499295 * days).to_radians();
    let correction = 6.289 * lunar.sin()
        + 1.274 * (2. * d - lunar).sin()
        + 0.658 * (2. * d).sin()
        + 0.214 * (2. * lunar).sin()
        - 2.101 * sun.sin();
    let angle = d + correction.to_radians();
    let lit = ((1. - angle.cos()) * 50.).round() as i8;
    if (angle.sin() < 0.) != southern {
        -lit
    } else {
        lit
    }
}

// The moon traces the complementary arc from sunset to sunrise.
fn sky(location: RiverLocation, [year, month, day, hour, minute]: [u16; 5]) -> Sky {
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][usize::from(month - 1)];
    let days = before + day - 1 + u16::from(leap && month > 2);
    let minutes = f64::from(hour * 60 + minute);
    let gamma = std::f64::consts::TAU * (f64::from(days) + minutes / 1440. - 0.5)
        / if leap { 366. } else { 365. };
    let (s, c) = gamma.sin_cos();
    let (s2, c2) = (2. * gamma).sin_cos();
    let (s3, c3) = (3. * gamma).sin_cos();
    let correction =
        229.18 * (0.000075 + 0.001868 * c - 0.032077 * s - 0.014615 * c2 - 0.040849 * s2);
    let declination = 0.006918 - 0.399912 * c + 0.070257 * s - 0.006758 * c2 + 0.000907 * s2
        - 0.002697 * c3
        + 0.00148 * s3;
    let angle = ((minutes + correction) / 4. + location.longitude - 180.).to_radians();
    let (lat_s, lat_c) = location.latitude.to_radians().sin_cos();
    // Apparent sunrise includes refraction and the radius of the solar disc.
    // Comparing altitude directly also handles polar day and polar night.
    let horizon = (-0.833_f64).to_radians().sin();
    let base = lat_s * declination.sin();
    let swing = lat_c * declination.cos();
    let dark = base + swing * angle.cos() < horizon;
    let half_day = if swing < 1e-10 {
        if dark { 0. } else { std::f64::consts::PI }
    } else {
        ((horizon - base) / swing).clamp(-1., 1.).acos()
    };
    let signed = angle.sin().atan2(angle.cos());
    let (offset, length) = if dark {
        let pi = std::f64::consts::PI;
        (signed - pi.copysign(signed), pi - half_day)
    } else {
        (signed, half_day)
    };
    Sky {
        moon: moon([year, month, day, hour, minute], location.latitude < 0.),
        dark,
        progress: (0.5 + 0.5 * offset / length.max(1e-9)).clamp(0., 1.) as f32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solar_arc_crosses_noon_and_wraps_at_the_date_line() {
        for longitude in [0., 180., -180.] {
            let at = |hour| {
                sky(
                    RiverLocation {
                        latitude: 0.,
                        longitude,
                    },
                    [2026, 3, 21, hour, 0],
                )
                .progress
            };
            let noon = if longitude == 0. { 12 } else { 0 };
            assert!(at((noon + 19) % 24) < 0.15);
            assert!((at(noon) - 0.5).abs() < 0.03);
            assert!(at((noon + 5) % 24) > 0.85);
        }
    }

    #[test]
    fn lunar_disc_matches_usno_december_2026_phases() {
        // https://aa.usno.navy.mil/calculated/moon/phases?year=2026
        for (day, hour, minute, expected) in [
            (9, 0, 52, 0),
            (17, 5, 42, 50),
            (24, 1, 28, 100),
            (30, 18, 59, -50),
        ] {
            let stamp = [2026, 12, day, hour, minute];
            let lit = moon(stamp, false);
            assert_eq!(moon(stamp, true), -lit);
            let value = if expected == 100 { lit.abs() } else { lit };
            assert!(value.abs_diff(expected) <= 1, "{day}: {lit}");
        }
    }

    #[test]
    fn moon_moves_through_midnight() {
        let at = |hour| {
            sky(
                RiverLocation {
                    latitude: 0.,
                    longitude: 0.,
                },
                [2026, 3, 21, hour, 0],
            )
        };
        let mut previous = 0.;
        for hour in [19, 23, 0, 1, 5] {
            let s = at(hour);
            assert!(s.dark && s.progress > previous);
            previous = s.progress;
        }
        assert!((at(0).progress - 0.5).abs() < 0.03);
    }

    #[test]
    fn london_sunrise_and_sunset_in_utc() {
        let night = |month, hour, minute| {
            is_night(
                reference("GMT Standard Time").unwrap().1,
                [2026, month, 21, hour, minute],
            )
        };
        assert!(night(6, 3, 30));
        assert!(!night(6, 3, 55));
        assert!(!night(6, 20, 10));
        assert!(night(6, 20, 35));
        assert!(night(12, 7, 50));
        assert!(!night(12, 8, 20));
        assert!(!night(12, 15, 40));
        assert!(night(12, 16, 10));
    }

    #[test]
    fn auto_location_tracks_the_local_sun_and_unknown_zones_use_local_hours() {
        let at = [2026, 3, 21, 12, 0];
        let night = |zone| is_night(reference(zone).unwrap().1, at);
        assert!(night("Pacific Standard Time"));
        assert!(!night("GMT Standard Time"));
        assert!(night("AUS Eastern Standard Time"));
        assert_eq!(reference("Nepal Standard Time").unwrap().1.longitude, 85.3);
        assert_eq!(reference("UTC"), None);
        assert_eq!([5, 6, 17, 18].map(clock_night), [true, false, false, true]);
        let mut ids = std::collections::BTreeSet::new();
        for &(key, city, lat, lon) in zones::ZONES {
            assert!(ids.insert(key) && !city.is_empty());
            assert!((-90.0..=90.).contains(&lat) && (-180.0..=180.).contains(&lon));
        }
    }

    #[test]
    fn handles_polar_days_leap_days_and_the_date_line() {
        let pole = RiverLocation {
            latitude: 90.,
            longitude: 0.,
        };
        assert!(!is_night(pole, [2024, 6, 21, 0, 0]));
        assert!(is_night(pole, [2024, 12, 21, 12, 0]));
        for longitude in [-180., 180.] {
            let place = RiverLocation {
                latitude: 0.,
                longitude,
            };
            assert!(!is_night(place, [2024, 2, 29, 0, 0]));
            assert!(is_night(place, [2024, 3, 1, 12, 0]));
        }
    }
}
