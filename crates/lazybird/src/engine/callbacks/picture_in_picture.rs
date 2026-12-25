use super::*;

pub(super) unsafe extern "C" fn on_picture_in_picture(
    context: *mut c_void,
    update: *const sys::LbPictureInPicture,
) {
    // SAFETY: The engine calls back with its context and an update that is valid for the call.
    let (shared, update) = unsafe { (shared(context), &*update) };
    let layer = NonZeroU32::new(update.context_id);
    let size = PictureInPictureSize {
        size: gpui::size(update.width as f32, update.height as f32),
        minimum: gpui::size(update.minimum_width as f32, update.minimum_height as f32),
        maximum: gpui::size(update.maximum_width as f32, update.maximum_height as f32),
    };
    let event = match update.event {
        sys::LB_PICTURE_IN_PICTURE_OPEN => PictureInPictureEvent::Open { size, layer },
        sys::LB_PICTURE_IN_PICTURE_RESIZE => PictureInPictureEvent::Resize(size),
        sys::LB_PICTURE_IN_PICTURE_REMOTE_LAYER => PictureInPictureEvent::LayerChanged(layer),
        sys::LB_PICTURE_IN_PICTURE_BACK_TO_TAB => PictureInPictureEvent::BackToTab,
        sys::LB_PICTURE_IN_PICTURE_PRESS_HANDLED => PictureInPictureEvent::PressHandled {
            page_claimed_press: update.page_claimed_press,
        },
        _ => PictureInPictureEvent::Close,
    };
    shared.send(EngineEvent::PictureInPicture(PictureInPictureChange {
        tab: update.tab,
        owner_tab: update.owner_tab,
        event,
    }));
}
