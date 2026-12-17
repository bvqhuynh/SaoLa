#![forbid(unsafe_code)]
//! SaoLa's integration boundary for the official Servo release.
//! Keep the native event loop and the delegate's application policy in the shell.

use std::path::PathBuf;
use std::rc::Rc;

use euclid::Scale;
use servo::{Servo, ServoBuilder, UserContentManager, UserScript, WebViewBuilder};
use url::Url;

pub use servo::{
    Code, CompositionEvent, CompositionState, Cursor, DeviceIntPoint, DeviceIntRect, DevicePoint,
    EmbedderControl, EventLoopWaker, ImeEvent, InputEvent, JSValue, Key, KeyState, KeyboardEvent,
    LoadStatus, Location, Modifiers, MouseButton, MouseButtonAction, MouseButtonEvent,
    MouseLeftViewportEvent, MouseMoveEvent, NamedKey, NavigationRequest, OffscreenRenderingContext,
    Opts, PermissionRequest, Preferences, RenderingContext, TraversalId, WebView, WebViewDelegate,
    WheelDelta, WheelEvent, WheelMode, WindowRenderingContext,
};

pub const RELEASE: &str = include_str!("../../../servo-release.txt").trim_ascii();
pub const REVISION: &str = include_str!("../../../servo-revision.txt").trim_ascii();

pub struct Engine {
    content: Rc<UserContentManager>,
    servo: Servo,
}

impl Engine {
    pub fn start(
        waker: Box<dyn EventLoopWaker>,
        storage: Option<PathBuf>,
        cache: Option<PathBuf>,
        mut options: Opts,
        mut preferences: Preferences,
    ) -> Self {
        configure_storage(&mut options, &mut preferences, storage, cache);
        // Sites use this during startup to defer offscreen content.
        preferences.dom_intersection_observer_enabled = true;
        // Servo 0.9 leaves SVG gradient stop properties disabled in Stylo.
        stylo_static_prefs::set_pref!("layout.css.svg-properties.enabled", true);
        let servo = ServoBuilder::default()
            .opts(options)
            .preferences(preferences)
            .event_loop_waker(waker)
            .build();
        servo.setup_logging();
        let content = Rc::new(UserContentManager::new(&servo));
        content.add_script(Rc::new(UserScript::new(
            include_str!("svg-paint.js").to_owned(),
            None,
        )));
        Self { content, servo }
    }

    pub fn spin_event_loop(&self) {
        self.servo.spin_event_loop();
    }

    pub fn new_view(
        &self,
        surface: Rc<OffscreenRenderingContext>,
        url: Url,
        scale: f32,
        delegate: Rc<dyn WebViewDelegate>,
    ) -> WebView {
        WebViewBuilder::new(&self.servo, surface)
            .user_content_manager(self.content.clone())
            .url(url)
            .hidpi_scale_factor(Scale::new(scale))
            .delegate(delegate)
            .build()
    }
}

// Servo 0.9 creates a temporary client storage directory when config_dir
// is absent. With temporary_storage=true its HTTP cache would instead use
// a shared file in the OS temp directory. Leave the disk cache disabled
// unless a managed profile supplies its own SQLite path.
fn configure_storage(
    options: &mut Opts,
    preferences: &mut Preferences,
    storage: Option<PathBuf>,
    cache: Option<PathBuf>,
) {
    options.temporary_storage = false;
    preferences.network_http_disk_cache = storage
        .as_ref()
        .and(cache)
        .map(|path| path.join("cache.sqlite3"))
        .and_then(|path| path.into_os_string().into_string().ok())
        .unwrap_or_default();
    options.config_dir = storage;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_managed_profiles_use_a_disk_cache() {
        let mut options = Opts::default();
        let mut prefs = Preferences::default();
        let storage = PathBuf::from("storage");
        let cache = PathBuf::from("cache");
        configure_storage(
            &mut options,
            &mut prefs,
            Some(storage.clone()),
            Some(cache.clone()),
        );
        assert_eq!(options.config_dir, Some(storage));
        assert_eq!(
            PathBuf::from(&prefs.network_http_disk_cache),
            cache.join("cache.sqlite3")
        );

        configure_storage(&mut options, &mut prefs, None, None);
        assert!(options.config_dir.is_none());
        assert!(!options.temporary_storage);
        assert!(prefs.network_http_disk_cache.is_empty());
    }
}
