use super::*;
use crate::integrations::output::Event;

#[test]
fn drain_waits_for_queued_and_running_saves_even_if_they_fail() {
    let (output, events) = Output::capture();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        use std::time::Duration;

        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, ready) = std::sync::mpsc::channel();
        let save = Background::Save(Category::Mapping, output).run(move || {
            entered.send(()).unwrap();
            ready.recv().unwrap();
            Err::<(), _>(io::Error::other(
                padnorm_message::message::err_mapping_external_change(),
            ))
        });

        // 尚未轮询写任务时，退出仍能看见已排队的保存。
        let mut drained = std::pin::pin!(Background::Detached.run(|| {
            wait_for_saves();
            Ok(())
        }));
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut drained)
                .await
                .is_err()
        );
        let saving = tokio::spawn(save);
        started.await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(10), &mut drained)
                .await
                .is_err()
        );
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(5), drained)
            .await
            .unwrap()
            .unwrap();
        // 像关闭时丢弃页面完成消息一样，无须取任务结果就能得到报错。
        drop(saving);
        let Event::Notification(notice) = events.try_recv().unwrap() else {
            panic!("保存失败应投递通知");
        };
        assert!(events.try_recv().is_err());
        assert_eq!(notice.category, Category::Mapping);
        assert_eq!(
            notice.message,
            padnorm_message::message::err_mapping_external_change()
        );
    });
}
