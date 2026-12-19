//! 各页面独立持有的草稿历史。只保存编辑前的值，连续拖动合并到同一步。

use std::collections::VecDeque;

use iced_controls::interaction::Event;
use iced_controls::interaction::keyboard;
use iced_controls::interaction::mouse;
use iced_controls::interaction::touch;
use iced_controls::runtime::Subscription;
use iced_controls::runtime::event;
use iced_controls::runtime::window;

#[derive(Debug, Clone)]
pub(in crate::ui) struct History<T, K = ()> {
    past: VecDeque<T>,
    future: Vec<T>,
    editing: Option<K>,
}

impl<T, K> Default for History<T, K> {
    fn default() -> Self {
        Self {
            past: VecDeque::new(),
            future: Vec::new(),
            editing: None,
        }
    }
}

impl<T, K> History<T, K> {
    pub(in crate::ui) fn record(&mut self, before: T, after: &T, merge: Option<K>)
    where
        T: PartialEq,
        K: PartialEq,
    {
        if &before == after {
            return;
        }
        self.future.clear();
        if merge.is_none() || self.editing != merge {
            // 每个设备独立保留草稿，限制长时间编辑时的快照占用。
            if self.past.len() == 64 {
                self.past.pop_front();
            }
            self.past.push_back(before);
            self.editing = merge;
        } else if self.past.back() == Some(after) {
            self.past.pop_back();
            self.end_edit();
        }
    }

    pub(in crate::ui) fn end_edit(&mut self) {
        self.editing = None;
    }

    pub(in crate::ui) fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub(in crate::ui) fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub(in crate::ui) fn undo(&mut self, current: T) -> Option<T> {
        self.end_edit();
        let previous = self.past.pop_back()?;
        self.future.push(current);
        Some(previous)
    }

    pub(in crate::ui) fn redo(&mut self, current: T) -> Option<T> {
        self.end_edit();
        let next = self.future.pop()?;
        self.past.push_back(current);
        Some(next)
    }

    pub(in crate::ui) fn clear(&mut self) {
        self.end_edit();
        self.past.clear();
        self.future.clear();
    }
}

// 控件即使捕获了释放事件，也要结束当前编辑，避免下一次拖动被并入上一次。
pub(in crate::ui) fn edit_finished() -> Subscription<()> {
    event::listen_with(|event, _, _| match event {
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
        | Event::Touch(touch::Event::FingerLifted { .. } | touch::Event::FingerLost { .. })
        | Event::Keyboard(keyboard::Event::KeyReleased {
            key: keyboard::Key::Named(keyboard::key::Named::Enter | keyboard::key::Named::Tab),
            ..
        })
        | Event::Window(window::Event::Unfocused) => Some(()),
        _ => None,
    })
}

#[cfg(test)]
#[path = "../../../tests/src/ui/workspace/history_test.rs"]
mod tests;
