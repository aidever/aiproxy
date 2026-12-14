//! A disabled preference is not authority to change someone else's network.
//! Reading and disabling run in the same blocking operation, after draining the guard.
//! None is a fresh process or an unverified write. Do not infer ownership from port numbers.

pub(crate) fn release<T: Eq, E>(
    receipt: Option<&T>,
    read: impl FnOnce() -> Result<T, E>,
    disable: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    if let Some(expected) = receipt
        && &read()? == expected
    {
        disable()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::release;
    use std::cell::Cell;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Setting {
        Manual(u16),
        Pac(&'static str),
        Off,
    }

    #[test]
    fn disabled_start_stop_and_crash_restart_never_authorize_a_write() {
        for value in [
            Setting::Manual(7897),
            Setting::Pac("http://company/proxy.pac"),
            Setting::Manual(17897),
        ] {
            for _ in 0..3 {
                let result = release(None, || Ok::<_, ()>(value), || panic!("no receipt"));
                assert_eq!(result, Ok(()));
            }
        }
    }

    #[test]
    fn external_changes_after_takeover_are_preserved_in_both_modes() {
        for owned in [
            Setting::Manual(17897),
            Setting::Pac("http://127.0.0.1:44000/commands/pac"),
        ] {
            for actual in [
                Setting::Manual(7897),
                Setting::Pac("http://company/proxy.pac"),
                Setting::Off,
            ] {
                let result = release(Some(&owned), || Ok::<_, ()>(actual), || panic!("foreign state"));
                assert_eq!(result, Ok(()));
            }
        }
    }

    #[test]
    fn only_the_unchanged_complete_receipt_permits_a_disable() {
        for owned in [
            Setting::Manual(17897),
            Setting::Pac("http://127.0.0.1:44000/commands/pac"),
        ] {
            let current = Cell::new(owned);
            let writes = Cell::new(0);
            for _ in 0..2 {
                let result = release(
                    Some(&owned),
                    || Ok::<_, ()>(current.get()),
                    || {
                        writes.set(writes.get() + 1);
                        current.set(Setting::Off);
                        Ok(())
                    },
                );
                assert_eq!(result, Ok(()));
            }
            assert_eq!(writes.get(), 1);
        }
    }

    #[test]
    fn failed_snapshot_is_not_permission_to_clear() {
        let result = release(
            Some(&Setting::Manual(17897)),
            || Err("read failed"),
            || panic!("unknown state"),
        );
        assert_eq!(result, Err("read failed"));
    }
}
