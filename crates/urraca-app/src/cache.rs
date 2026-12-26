//! Keeps only the images used most recently in memory. Adapted from GPUI's `image_gallery` example.

use std::{collections::HashMap, sync::Arc};

use futures::FutureExt;
use gpui::{
    App, Asset, AssetLogger, Context, ImageAssetLoader, ImageCache, ImageCacheError,
    ImageCacheItem, RenderImage, Resource, Window, hash,
};

pub struct LruImages {
    max: usize,
    /// Most recent first.
    order: Vec<u64>,
    items: HashMap<u64, ImageCacheItem>,
}

impl LruImages {
    pub fn new(max: usize, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| {
            for (_, mut item) in std::mem::take(&mut this.items) {
                if let Some(Ok(image)) = item.get() {
                    cx.drop_image(image, None);
                }
            }
        })
        .detach();
        Self {
            max,
            order: Vec::new(),
            items: HashMap::new(),
        }
    }
}

impl ImageCache for LruImages {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let key = hash(resource);
        if let Some(item) = self.items.get_mut(&key) {
            if self.order.first() != Some(&key) {
                self.order.retain(|k| *k != key);
                self.order.insert(0, key);
            }
            return item.get();
        }
        let load = AssetLogger::<ImageAssetLoader>::load(resource.clone(), cx);
        let task = cx.background_executor().spawn(load).shared();
        while self.order.len() >= self.max {
            let Some(old) = self.order.pop() else { break };
            if let Some(Some(Ok(image))) = self.items.remove(&old).map(|mut i| i.get()) {
                cx.drop_image(image, Some(window));
            }
        }
        self.items
            .insert(key, ImageCacheItem::Loading(task.clone()));
        self.order.insert(0, key);
        let view = window.current_view();
        window
            .spawn(cx, async move |cx| {
                let _ = task.await;
                cx.on_next_frame(move |_, cx| cx.notify(view));
            })
            .detach();
        None
    }
}
