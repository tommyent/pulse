//! The pointer coming back to the very pixel it left a window on. winit drops a move to the position it last saw and
//! doesn't forget that position when the pointer leaves, so egui, which does, stays without a pointer: no hover, and
//! clicks and the wheel go nowhere until the mouse moves. Seen when a window over a resting pointer is closed by key.

const WM_MOUSEMOVE: u32 = 0x0200;
const WM_MOUSELEAVE: u32 = 0x02a3;

/// Hands `msg` to winit through `send`. The first pointer message after the pointer left the window goes after a move
/// one pixel to the side and one to where the pointer is. No button is down for egui then, so it can't spoil a click.
/// `left` is whether the pointer is out of the window; `position` its place in the window's client area.
pub fn deliver(msg: u32, left: &mut bool, position: impl FnOnce() -> [i16; 2], mut send: impl FnMut(u32, isize)) {
    if msg == WM_MOUSELEAVE {
        *left = true;
    } else if (WM_MOUSEMOVE..=0x020e).contains(&msg) && std::mem::take(left) {
        let [x, y] = position();
        let at = |x: i16| ((y as u16 as u32) << 16 | x as u16 as u32) as i32 as isize;
        send(WM_MOUSEMOVE, at(if x > 0 { x - 1 } else { x + 1 }));
        send(WM_MOUSEMOVE, at(x));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// winit 0.30's handling of the three messages, and egui-winit's pointer.
    #[derive(Default)]
    struct Winit {
        last: Option<isize>,
        pointer: Option<isize>,
        clicks: u32,
        moves: u32,
    }

    impl Winit {
        fn receive(&mut self, msg: u32, l: isize) {
            match msg {
                WM_MOUSEMOVE if self.last != Some(l) => {
                    self.last = Some(l);
                    self.pointer = Some(l);
                    self.moves += 1;
                }
                WM_MOUSELEAVE => self.pointer = None,
                0x0201 | 0x020a if self.pointer.is_some() => self.clicks += 1,
                _ => {}
            }
        }
    }

    #[test]
    fn a_pointer_back_on_the_same_pixel_hovers_clicks_and_scrolls() {
        for [x, y] in [[10, 20], [0, 0], [-3, 7]] {
            let at = ((y as u16 as u32) << 16 | x as u16 as u32) as i32 as isize;
            for first in [WM_MOUSEMOVE, 0x0201, 0x020a] {
                let (mut winit, mut left) = (Winit::default(), false);
                let mut message = |winit: &mut Winit, msg| {
                    deliver(msg, &mut left, || [x, y], |msg, l| winit.receive(msg, l));
                    winit.receive(msg, at);
                };
                message(&mut winit, WM_MOUSEMOVE);
                assert_eq!(winit.moves, 1, "an ordinary move is passed on alone");
                message(&mut winit, WM_MOUSELEAVE);
                assert_eq!(winit.pointer, None);
                message(&mut winit, first);
                assert_eq!(winit.pointer, Some(at), "{x},{y}: hover after {first:#x}");
                assert_eq!(winit.clicks, u32::from(first != WM_MOUSEMOVE));
                let moves = winit.moves;
                message(&mut winit, 0x0201);
                assert_eq!(
                    (winit.moves, winit.clicks),
                    (moves, 1 + u32::from(first != WM_MOUSEMOVE)),
                    "no more nudges"
                );
            }
        }
    }
}
