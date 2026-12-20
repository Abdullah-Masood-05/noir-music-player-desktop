use std::time::{Duration, Instant};

use gpui_kit::component::scroll::Scrollbar;
use gpui_kit::component::InteractiveElementExt;
use gpui_kit::*;

pub fn tab_transition(id: impl Into<ElementId>, content: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .w_full()
        .overflow_hidden()
        .child(content)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(240)).with_easing(ease_out_quint),
            move |element, progress| {
                let slide = 1.0 - progress;
                element.relative().left(relative(slide * 0.04))
            },
        )
        .into_any_element()
}

pub fn modal_transition(id: impl Into<ElementId>, content: impl IntoElement) -> AnyElement {
    div()
        .w_full()
        .flex()
        .justify_center()
        .child(content)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(220)).with_easing(ease_out_quint),
            move |element, progress| {
                let y = (1.0 - progress) * 20.0;
                element.relative().top(px(y)).opacity(progress)
            },
        )
        .into_any_element()
}

/// Drops a dropdown panel into place. The panel positions itself absolutely,
/// so the slide uses a margin: touching `position` here would detach it from
/// the corner it is anchored to.
pub fn menu_transition(id: impl Into<ElementId>, panel: Div) -> AnyElement {
    panel
        .with_animation(
            id,
            Animation::new(Duration::from_millis(140)).with_easing(ease_out_quint),
            move |element, progress| {
                element
                    .mt(px((1.0 - progress) * -8.0))
                    .opacity(progress.clamp(0.0, 1.0))
            },
        )
        .into_any_element()
}

pub fn backdrop_transition(id: impl Into<ElementId>, content: impl IntoElement) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .on_scroll_wheel(|_, _, cx| {
            cx.stop_propagation();
        })
        .child(content)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(180)),
            move |element, progress| element.opacity(progress),
        )
        .into_any_element()
}

pub fn bubbly_spring(t: f32) -> f32 {
    if t <= 0.0 {
        0.0
    } else if t >= 1.0 {
        1.0
    } else {
        let s = 1.70158;
        let t = t - 1.0;
        t * t * ((s + 1.0) * t + s) + 1.0
    }
}

#[allow(dead_code)]
pub fn bubbly_pop(t: f32) -> f32 {
    if t <= 0.0 {
        0.0
    } else if t >= 1.0 {
        1.0
    } else {
        let decay = (-5.5 * t).exp();
        1.0 - decay * (t * std::f32::consts::PI * 3.0).cos()
    }
}

fn ease_out_quint(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(5)
}

#[allow(dead_code)]
pub fn bubble_pop_item(id: impl Into<ElementId>, content: impl IntoElement) -> AnyElement {
    div()
        .w_full()
        .child(content)
        .with_animation(
            id,
            Animation::new(Duration::from_millis(220)).with_easing(bubbly_spring),
            move |element, progress| element.opacity(progress.clamp(0.0, 1.0)),
        )
        .into_any_element()
}

pub fn smooth_scroll(id: impl Into<ElementId>, content: impl IntoElement) -> SmoothScroll {
    SmoothScroll {
        id: id.into(),
        content: content.into_any_element(),
    }
}

#[derive(IntoElement)]
pub struct SmoothScroll {
    id: ElementId,
    content: AnyElement,
}

struct ScrollMotion {
    handle: ScrollHandle,
    axis: Axis,
    target: Option<f32>,
    last_offset: f32,
    last_frame: Option<Instant>,
}

fn clamp_offset(offset: f32, maximum: f32) -> f32 {
    offset.clamp(-maximum.max(0.0), 0.0)
}

fn approach(current: f32, target: f32, elapsed: f32) -> f32 {
    let next = current + (target - current) * (1.0 - (-elapsed.max(0.0) / 0.055).exp());
    if (target - next).abs() < 0.25 {
        target
    } else {
        next
    }
}

/// What one wheel notch should do to a scroll region.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wheel {
    /// Nothing to do, leave the event alone.
    Ignore,
    /// The region cannot move any further that way: let the event bubble so
    /// an enclosing region can take it.
    Propagate,
    /// The region takes the event and eases toward `target` (`None` when
    /// already settled).
    Absorb { target: Option<f32> },
}

/// Decides what a wheel `delta` does, given the `current` offset, the eased
/// target still being approached (`pending`) and the scrollable `maximum`.
/// With `propagate_at_edge`, a notch pushing against an edge that has already
/// been reached is handed on rather than swallowed.
fn wheel_step(
    current: f32,
    pending: Option<f32>,
    maximum: f32,
    delta: f32,
    propagate_at_edge: bool,
) -> Wheel {
    if delta == 0.0 || !delta.is_finite() {
        return Wheel::Ignore;
    }
    let base = clamp_offset(pending.unwrap_or(current), maximum);
    let target = clamp_offset(base + delta, maximum);
    if target == base {
        // Pushing against an edge. Only hand the event on once the region has
        // actually arrived there, so a flick does not leak into the page
        // while the last stretch is still easing in.
        if propagate_at_edge && (current - base).abs() <= 0.5 {
            return Wheel::Propagate;
        }
        return Wheel::Absorb {
            target: pending.map(|_| base).filter(|base| *base != current),
        };
    }
    Wheel::Absorb {
        target: (target != current).then_some(target),
    }
}

/// The part of a wheel delta that moves a region along `axis`. A plain mouse
/// wheel only reports vertical lines, so a horizontal region reads those as
/// its own; tilt wheels and shift-scroll report horizontal lines.
fn wheel_axis_delta(axis: Axis, x: f32, y: f32) -> f32 {
    match axis {
        Axis::Vertical => y,
        Axis::Horizontal if y.abs() >= x.abs() => y,
        Axis::Horizontal => x,
    }
}

/// Which edges of a scroll region have more content beyond them, as
/// `(before, after)`, for fading the clipped side.
pub fn scroll_edges(offset: f32, maximum: f32) -> (bool, bool) {
    let maximum = maximum.max(0.0);
    (offset < -0.5, maximum > 0.5 && offset > -maximum + 0.5)
}

fn along(point: Point<Pixels>, axis: Axis) -> f32 {
    match axis {
        Axis::Vertical => f32::from(point.y),
        Axis::Horizontal => f32::from(point.x),
    }
}

impl ScrollMotion {
    fn new(handle: ScrollHandle, axis: Axis) -> Self {
        Self {
            handle,
            axis,
            target: None,
            last_offset: 0.0,
            last_frame: None,
        }
    }

    fn cancel(&mut self) {
        self.target = None;
        self.last_frame = None;
    }

    fn set(&self, value: f32) {
        let offset = self.handle.offset();
        self.handle.set_offset(match self.axis {
            Axis::Vertical => point(offset.x, px(value)),
            Axis::Horizontal => point(px(value), offset.y),
        });
    }

    fn advance(&mut self, reduced: bool) -> bool {
        let Some(target) = self.target else {
            return false;
        };
        let current = along(self.handle.offset(), self.axis);
        if (current - self.last_offset).abs() > 0.5 {
            // Something else moved it (scrollbar drag, scroll-to-item).
            self.cancel();
            return false;
        }
        let maximum = along(self.handle.max_offset(), self.axis);
        let target = clamp_offset(target, maximum);
        let now = Instant::now();
        let elapsed = self
            .last_frame
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32());
        let next = if reduced {
            target
        } else {
            clamp_offset(approach(current, target, elapsed), maximum)
        };
        self.set(next);
        self.last_offset = next;
        self.last_frame = Some(now);
        self.target = (next != target).then_some(target);
        self.target.is_some()
    }

    /// Applies one wheel notch of `delta` pixels.
    fn wheel(&mut self, delta: f32, propagate_at_edge: bool) -> Wheel {
        let current = along(self.handle.offset(), self.axis);
        let maximum = along(self.handle.max_offset(), self.axis);
        // A target is only still ours if nothing else has moved the offset.
        let pending = self
            .target
            .filter(|_| (current - self.last_offset).abs() <= 0.5);
        let outcome = wheel_step(current, pending, maximum, delta, propagate_at_edge);
        if let Wheel::Absorb { target } = outcome {
            self.target = target;
            self.last_offset = current;
            // Keep the running clock of an animation already under way, so
            // easing stays frame-rate independent across rapid notches.
            if pending.is_none() || self.last_frame.is_none() {
                self.last_frame = Some(Instant::now());
            }
        }
        outcome
    }

    /// Feeds a wheel event to the region. Returns true when the region took
    /// it and the event should stop here.
    fn on_wheel(
        &mut self,
        event: &ScrollWheelEvent,
        line_height: Pixels,
        reduced: bool,
        propagate_at_edge: bool,
    ) -> bool {
        // Trackpads scroll natively; so does a vertical region with reduced
        // motion. A horizontal region still has to turn the wheel's vertical
        // lines into sideways travel, which GPUI will not do for it.
        if event.delta.precise() || (reduced && self.axis == Axis::Vertical) {
            self.cancel();
            return false;
        }
        let delta = event.delta.pixel_delta(line_height);
        let delta = wheel_axis_delta(self.axis, f32::from(delta.x), f32::from(delta.y));
        matches!(self.wheel(delta, propagate_at_edge), Wheel::Absorb { .. })
    }
}

impl RenderOnce for SmoothScroll {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state((self.id.clone(), "motion"), cx, |_, _| {
            ScrollMotion::new(ScrollHandle::default(), Axis::Vertical)
        });
        let reduced = cx.reduce_motion();
        if state.update(cx, |state, _| state.advance(reduced)) {
            window.request_animation_frame();
        }
        let handle = state.read(cx).handle.clone();
        let cancel = state.clone();
        div()
            .id(self.id.clone())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .relative()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cancel.update(cx, |state, _| state.cancel());
            })
            .child(
                div()
                    .id((self.id.clone(), "viewport"))
                    .size_full()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .lock_scroll_axis()
                    .track_scroll(&handle)
                    .child(
                        div()
                            .id((self.id.clone(), "content"))
                            .w_full()
                            .min_h_full()
                            .flex_none()
                            .on_scroll_wheel(move |event, window, cx| {
                                let reduced = cx.reduce_motion();
                                let line_height = window.line_height();
                                state.update(cx, |state, cx| {
                                    if state.on_wheel(event, line_height, reduced, false) {
                                        cx.stop_propagation();
                                        cx.notify();
                                    }
                                });
                            })
                            .child(self.content),
                    ),
            )
            .child(
                div().absolute().inset_0().child(
                    Scrollbar::vertical(&handle)
                        .id((self.id.clone(), "scrollbar"))
                        .viewport_from_layout(),
                ),
            )
    }
}

/// A scroll handle that survives re-renders, for regions whose scroll state
/// must outlive the view that rebuilds them every tick.
pub fn keyed_scroll_handle(
    id: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> ScrollHandle {
    window
        .use_keyed_state((id.into(), "scroll-handle"), cx, |_, _| {
            ScrollHandle::default()
        })
        .read(cx)
        .clone()
}

/// Eased wheel scrolling for a region that does its own native scrolling,
/// such as a virtual list, which cannot be wrapped in [`smooth_scroll`].
///
/// Place it as the last child of a `relative` container that holds the
/// scrollable region tracked by `handle`. It paints nothing: it lays an
/// invisible overlay over the container, so it sits in front of the region
/// for wheel dispatch (and behind any dialog or menu drawn later), and eases
/// the handle toward each wheel notch the way [`smooth_scroll`] does. Precise
/// (trackpad) deltas and reduced motion are left to the region.
///
/// With `Axis::Horizontal`, a plain wheel's vertical lines move the region
/// sideways. `propagate_at_edge` hands a notch on to the enclosing region once
/// this one has reached the end it is being pushed toward.
pub fn smooth_wheel(
    id: impl Into<ElementId>,
    handle: &ScrollHandle,
    axis: Axis,
    propagate_at_edge: bool,
) -> SmoothWheel {
    SmoothWheel {
        id: id.into(),
        handle: handle.clone(),
        axis,
        propagate_at_edge,
    }
}

#[derive(IntoElement)]
pub struct SmoothWheel {
    id: ElementId,
    handle: ScrollHandle,
    axis: Axis,
    propagate_at_edge: bool,
}

impl RenderOnce for SmoothWheel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let axis = self.axis;
        let handle = self.handle.clone();
        let state = window.use_keyed_state((self.id, "wheel"), cx, move |_, _| {
            ScrollMotion::new(handle, axis)
        });
        let reduced = cx.reduce_motion();
        let handle = self.handle;
        let animating = state.update(cx, |state, _| {
            state.handle = handle;
            state.advance(reduced)
        });
        if animating {
            window.request_animation_frame();
        }
        let propagate_at_edge = self.propagate_at_edge;
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                let state = state.clone();
                window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    let reduced = cx.reduce_motion();
                    let line_height = window.line_height();
                    state.update(cx, |state, cx| {
                        if state.on_wheel(event, line_height, reduced, propagate_at_edge) {
                            cx.stop_propagation();
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::Axis;

    use super::{
        approach, bubbly_pop, bubbly_spring, clamp_offset, scroll_edges, wheel_axis_delta,
        wheel_step, Wheel,
    };

    #[test]
    fn offsets_stay_inside_content() {
        assert_eq!(clamp_offset(20.0, 100.0), 0.0);
        assert_eq!(clamp_offset(-120.0, 100.0), -100.0);
        assert_eq!(clamp_offset(-20.0, 0.0), 0.0);
        assert_eq!(clamp_offset(-20.0, -10.0), 0.0);
        assert_eq!(clamp_offset(-20.0, 100.0), -20.0);
    }

    #[test]
    fn easing_is_frame_rate_independent() {
        let full = approach(0.0, -100.0, 0.032);
        let half = approach(approach(0.0, -100.0, 0.016), -100.0, 0.016);
        assert!((full - half).abs() < 0.001);
    }

    #[test]
    fn easing_reverses_and_settles_without_overshoot() {
        assert!(approach(-80.0, -20.0, 0.016) > -80.0);
        assert!(approach(-80.0, -20.0, 0.016) <= -20.0);
        assert_eq!(approach(-20.1, -20.0, 0.016), -20.0);
        assert_eq!(approach(0.0, -100.0, 10.0), -100.0);
    }

    #[test]
    fn bubbly_spring_and_pop_start_and_finish_properly() {
        assert_eq!(bubbly_spring(0.0), 0.0);
        assert_eq!(bubbly_spring(1.0), 1.0);
        assert!(bubbly_spring(0.8) > 1.0); // overshoots like a bubble
        assert_eq!(bubbly_pop(0.0), 0.0);
        assert_eq!(bubbly_pop(1.0), 1.0);
    }

    #[test]
    fn wheel_moves_toward_the_clamped_target() {
        // Wheel down (negative delta) from the start of a 500 px range.
        assert_eq!(
            wheel_step(0.0, None, 500.0, -100.0, true),
            Wheel::Absorb {
                target: Some(-100.0)
            }
        );
        // Rapid notches accumulate on the pending target, not the position.
        assert_eq!(
            wheel_step(-30.0, Some(-100.0), 500.0, -100.0, true),
            Wheel::Absorb {
                target: Some(-200.0)
            }
        );
        // And never run past the end.
        assert_eq!(
            wheel_step(-450.0, None, 500.0, -100.0, true),
            Wheel::Absorb {
                target: Some(-500.0)
            }
        );
        // Reversing mid-flight turns around from the pending target.
        assert_eq!(
            wheel_step(-30.0, Some(-100.0), 500.0, 40.0, true),
            Wheel::Absorb {
                target: Some(-60.0)
            }
        );
    }

    #[test]
    fn wheel_at_an_edge_propagates_only_when_asked_and_settled() {
        // At the start, pushing back, or at the end, pushing on.
        assert_eq!(wheel_step(0.0, None, 500.0, 60.0, true), Wheel::Propagate);
        assert_eq!(
            wheel_step(-500.0, None, 500.0, -60.0, true),
            Wheel::Propagate
        );
        // Nothing to scroll at all.
        assert_eq!(wheel_step(0.0, None, 0.0, -60.0, true), Wheel::Propagate);
        // A region that always keeps the wheel swallows it instead.
        assert_eq!(
            wheel_step(0.0, None, 500.0, 60.0, false),
            Wheel::Absorb { target: None }
        );
        // Still easing into the end: keep the event and the target.
        assert_eq!(
            wheel_step(-480.0, Some(-500.0), 500.0, -60.0, true),
            Wheel::Absorb {
                target: Some(-500.0)
            }
        );
        // Empty deltas are not wheel events.
        assert_eq!(wheel_step(0.0, None, 500.0, 0.0, true), Wheel::Ignore);
        assert_eq!(wheel_step(0.0, None, 500.0, f32::NAN, true), Wheel::Ignore);
    }

    #[test]
    fn horizontal_regions_read_the_vertical_wheel() {
        assert_eq!(wheel_axis_delta(Axis::Vertical, 5.0, -40.0), -40.0);
        assert_eq!(wheel_axis_delta(Axis::Horizontal, 0.0, -40.0), -40.0);
        assert_eq!(wheel_axis_delta(Axis::Horizontal, -40.0, 0.0), -40.0);
        assert_eq!(wheel_axis_delta(Axis::Horizontal, 30.0, -10.0), 30.0);
    }

    #[test]
    fn edges_show_where_more_content_waits() {
        assert_eq!(scroll_edges(0.0, 400.0), (false, true));
        assert_eq!(scroll_edges(-200.0, 400.0), (true, true));
        assert_eq!(scroll_edges(-400.0, 400.0), (true, false));
        assert_eq!(scroll_edges(0.0, 0.0), (false, false));
    }
}
