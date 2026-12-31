use iced::Subscription;

/// Subscribes to the global `Ctrl+Space` hotkey on Linux X11.
/// On non-Linux hosts this returns an empty subscription.
pub fn subscription() -> Subscription<()> {
    #[cfg(target_os = "linux")]
    {
        Subscription::run(linux_hotkey_stream)
    }

    #[cfg(not(target_os = "linux"))]
    {
        Subscription::none()
    }
}

#[cfg(target_os = "linux")]
fn linux_hotkey_stream() -> impl iced::futures::Stream<Item = ()> {
    use x11rb::connection::Connection;
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::{ConnectionExt, GrabMode, ModMask};

    const XK_SPACE: u32 = 0x0020;

    iced::stream::channel(16, |mut output| async move {
        std::thread::spawn(move || {
            let Ok((conn, screen_num)) = x11rb::connect(None) else {
                eprintln!("spotthings: failed to connect to X11 display for global hotkey");
                return;
            };

            let setup = conn.setup();
            let root = setup.roots[screen_num].root;
            let min_kc = setup.min_keycode;
            let max_kc = setup.max_keycode;

            let keycode = conn
                .get_keyboard_mapping(min_kc, max_kc.saturating_sub(min_kc) + 1)
                .ok()
                .and_then(|cookie| cookie.reply().ok())
                .and_then(|reply| {
                    let per_code = reply.keysyms_per_keycode as usize;
                    if per_code == 0 {
                        return None;
                    }
                    reply
                        .keysyms
                        .chunks(per_code)
                        .enumerate()
                        .find(|(_, syms)| syms.contains(&XK_SPACE))
                        .map(|(offset, _)| min_kc + offset as u8)
                })
                .unwrap_or(65);

            // Grab Ctrl+Space across all CapsLock/NumLock modifier states.
            let modifiers = [
                ModMask::CONTROL,
                ModMask::CONTROL | ModMask::LOCK,
                ModMask::CONTROL | ModMask::M2,
                ModMask::CONTROL | ModMask::LOCK | ModMask::M2,
            ];

            for mods in modifiers {
                if let Err(err) =
                    conn.grab_key(false, root, mods, keycode, GrabMode::ASYNC, GrabMode::ASYNC)
                {
                    eprintln!("spotthings: grab_key failed ({mods:?}): {err}");
                }
            }

            if let Err(err) = conn.flush() {
                eprintln!("spotthings: X11 flush failed: {err}");
                return;
            }

            loop {
                match conn.wait_for_event() {
                    Ok(Event::KeyPress(ev)) if ev.detail == keycode => {
                        let _ = output.try_send(());
                    }
                    Ok(_) => {}
                    Err(err) => {
                        eprintln!("spotthings: X11 hotkey event loop stopped: {err}");
                        break;
                    }
                }
            }
        });

        std::future::pending::<()>().await;
    })
}
