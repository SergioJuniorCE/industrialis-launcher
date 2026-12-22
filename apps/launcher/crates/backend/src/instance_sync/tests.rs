use super::*;
use crate::settings::{load_instance_settings, patch_instance_settings};
use serde_json::json;
use std::time::Duration;

struct Profile {
    paths: LauncherPaths,
    clock: std::cell::Cell<u64>,
}

impl Profile {
    fn new(ids: &[&str]) -> Self {
        let paths = LauncherPaths::new(
            std::env::temp_dir().join(format!("industrialis-sync-{}", uuid::Uuid::new_v4())),
        );
        for id in ids {
            let dir = paths.instance_dir(id).unwrap();
            std::fs::create_dir_all(dir.join(".minecraft/resourcepacks")).unwrap();
            std::fs::write(dir.join("mmc-pack.json"), "{}").unwrap();
            let settings = json!({"name": id, "pack_version": "2.8.4"});
            std::fs::write(paths.settings_path(id).unwrap(), settings.to_string()).unwrap();
        }
        Self {
            paths,
            clock: std::cell::Cell::new(1_700_000_000),
        }
    }
    fn file(&self, id: &str, rel: &str) -> std::path::PathBuf {
        self.paths.instance_dir(id).unwrap().join(rel)
    }
    /// What the game does on exit: rewrite its options with a newer timestamp.
    fn play(&self, id: &str, options: &str) {
        let path = self.file(id, ".minecraft/options.txt");
        std::fs::write(&path, options).unwrap();
        self.clock.set(self.clock.get() + 60);
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(self.clock.get());
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(time).unwrap();
    }
    fn options(&self, id: &str) -> String {
        std::fs::read_to_string(self.file(id, ".minecraft/options.txt")).unwrap()
    }
    fn add_pack(&self, id: &str, name: &str) {
        let raw =
            crate::content_archive::fixture(&[("pack.mcmeta", b"{\"pack\":{\"pack_format\":1}}")]);
        std::fs::write(
            self.file(id, &format!(".minecraft/resourcepacks/{name}")),
            raw,
        )
        .unwrap();
    }
    fn has_pack(&self, id: &str, name: &str) -> bool {
        self.file(id, &format!(".minecraft/resourcepacks/{name}"))
            .exists()
    }
    async fn enable(&self, id: &str) {
        self.patch(id, true).await;
    }
    async fn patch(&self, id: &str, on: bool) {
        let patch = json!({"sync_options": on});
        patch_instance_settings(&self.paths, id, patch.as_object().unwrap())
            .await
            .unwrap();
    }
    async fn launch(&self, id: &str) -> SyncReport {
        let settings = load_instance_settings(&self.paths, id).await.unwrap();
        let _lease = reserve_instances(&self.paths, &[id]).unwrap();
        let report = before_launch(&self.paths, id, &settings).await.unwrap();
        // The launcher replays overrides right after syncing.
        crate::pack_prep::apply_persistent_minecraft(&self.paths.instance_dir(id).unwrap())
            .await
            .unwrap();
        report
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.paths.base());
    }
}

#[tokio::test]
async fn an_edit_in_one_instance_reaches_the_others_and_back() {
    let p = Profile::new(&["a", "b"]);
    p.play("a", "fov:0.5\nkey_jump:57\nkey_nei.recipe:19:CONTROL\n");
    p.play("b", "fov:0.9\nkey_jump:30\nkey_only.b:44\n");
    p.enable("a").await;
    p.enable("b").await;

    let report = p.launch("b").await;
    // The first instance supplies the binds; unrelated options stay put.
    let b = p.options("b");
    assert_eq!(report.keybinds, 1);
    assert!(b.contains("fov:0.9\nkey_jump:57\n"), "{b}");
    assert!(b.contains("key_nei.recipe:19:CONTROL\n"), "{b}");
    assert_eq!(
        std::fs::read_to_string(p.file("b", ".minecraft/options.txt.before-sync")).unwrap(),
        "fov:0.9\nkey_jump:30\nkey_only.b:44\n"
    );

    // B has no NEI bind of its own, so the game drops that line.
    p.play("b", "fov:0.9\nkey_jump:33\nkey_only.b:44\n");
    p.launch("a").await;
    let a = p.options("a");
    assert!(
        a.starts_with("fov:0.5\nkey_jump:33\nkey_nei.recipe:19:CONTROL\n"),
        "{a}"
    );
    assert!(a.contains("key_only.b:44\n"), "{a}");

    p.play("a", "fov:0.5\nkey_jump:33\nkey_nei.recipe:19\n");
    p.launch("b").await;
    assert!(p.options("b").contains("key_nei.recipe:19\n"));
    // Nothing left to do: a second launch changes nothing.
    let settled = p.options("b");
    assert_eq!(p.launch("b").await, SyncReport::default());
    assert_eq!(p.options("b"), settled);
}

#[tokio::test]
async fn the_latest_of_two_conflicting_edits_wins_everywhere() {
    let p = Profile::new(&["a", "b", "c"]);
    for id in ["a", "b", "c"] {
        p.play(id, "key_jump:57\n");
        p.enable(id).await;
        p.launch(id).await;
    }
    p.play("b", "key_jump:2\n");
    p.play("a", "key_jump:1\n");
    for id in ["c", "b", "a"] {
        p.launch(id).await;
        assert_eq!(p.options(id), "key_jump:1\n", "{id}");
    }
}

#[tokio::test]
async fn instances_that_did_not_opt_in_are_untouched() {
    let p = Profile::new(&["a", "off", "vanilla"]);
    p.play("a", "key_jump:57\n");
    p.play("off", "key_jump:1\n");
    p.play("vanilla", "key_key.jump:key.keyboard.space\n");
    std::fs::write(
        p.paths.settings_path("vanilla").unwrap(),
        json!({"name": "vanilla", "imported": true, "sync_options": true}).to_string(),
    )
    .unwrap();
    p.enable("a").await;
    for id in ["a", "off", "vanilla"] {
        assert_eq!(p.launch(id).await, SyncReport::default());
    }
    assert_eq!(p.options("a"), "key_jump:57\n");
    assert_eq!(p.options("off"), "key_jump:1\n");
    assert_eq!(p.options("vanilla"), "key_key.jump:key.keyboard.space\n");
}

#[tokio::test]
async fn turning_sync_back_on_does_not_push_stale_binds() {
    let p = Profile::new(&["a", "b"]);
    for id in ["a", "b"] {
        p.play(id, "key_jump:57\n");
        p.enable(id).await;
        p.launch(id).await;
    }
    p.patch("b", false).await;
    p.play("b", "key_jump:1\n");
    p.launch("a").await;
    assert_eq!(p.options("a"), "key_jump:57\n");
    p.enable("b").await;
    p.launch("b").await;
    assert_eq!(p.options("b"), "key_jump:57\n");

    // With nobody else synced, the instance starts over with its own binds.
    p.patch("a", false).await;
    p.patch("b", false).await;
    p.play("b", "key_jump:9\n");
    p.enable("b").await;
    p.launch("b").await;
    assert_eq!(p.options("b"), "key_jump:9\n");
}

#[tokio::test]
async fn a_new_instance_gets_binds_and_packs_before_its_first_run() {
    let p = Profile::new(&["a", "new"]);
    p.add_pack("a", "Faithful.zip");
    p.play("a", "key_jump:33\nresourcePacks:[\"Faithful.zip\"]\n");
    p.enable("a").await;
    std::fs::remove_dir(p.file("new", ".minecraft/resourcepacks")).unwrap();
    p.enable("new").await;
    let report = p.launch("new").await;
    assert_eq!(report.packs, ["Faithful.zip"]);
    assert!(p.has_pack("new", "Faithful.zip"));
    let options = p.options("new");
    assert!(options.contains("key_jump:33"), "{options}");
    assert!(
        options.contains("resourcePacks:[\"Faithful.zip\"]"),
        "{options}"
    );
}

#[tokio::test]
async fn packs_spread_with_their_selection_and_removals_stick() {
    let p = Profile::new(&["a", "b"]);
    p.add_pack("a", "One.zip");
    p.add_pack("b", "Two é.zip");
    p.play("a", "resourcePacks:[\"One.zip\"]\n");
    p.play("b", "resourcePacks:[\"Two é.zip\"]\n");
    for id in ["a", "b", "a"] {
        if !load_instance_settings(&p.paths, id)
            .await
            .unwrap()
            .sync_options
        {
            p.enable(id).await;
        }
        p.launch(id).await;
    }
    for id in ["a", "b"] {
        assert!(
            p.has_pack(id, "One.zip") && p.has_pack(id, "Two é.zip"),
            "{id}"
        );
        let selected = parse_packs(p.options(id).as_bytes()).unwrap().unwrap();
        assert_eq!(selected.len(), 2, "{id}");
        assert!(p.options(id).is_ascii());
    }

    // Reordering in one instance reorders the other.
    p.play("b", "resourcePacks:[\"One.zip\",\"Two é.zip\"]\n");
    p.launch("a").await;
    p.play("b", "resourcePacks:[\"Two é.zip\",\"One.zip\"]\n");
    p.launch("a").await;
    assert_eq!(
        parse_packs(p.options("a").as_bytes()).unwrap().unwrap(),
        ["Two é.zip", "One.zip"]
    );

    // Removing a pack from B turns it off elsewhere, but deletes nothing, and
    // the copy still in A does not come back to B.
    crate::content::remove(&p.paths, "b", ContentKind::ResourcePack, "One.zip")
        .await
        .unwrap();
    p.launch("b").await;
    p.launch("a").await;
    p.launch("b").await;
    assert!(!p.has_pack("b", "One.zip"));
    assert!(p.has_pack("a", "One.zip"));
    assert_eq!(
        parse_packs(p.options("a").as_bytes()).unwrap().unwrap(),
        ["Two é.zip"]
    );
}

#[tokio::test]
async fn a_pack_enabled_after_an_empty_start_is_kept_and_shared() {
    let p = Profile::new(&["a", "b"]);
    for id in ["a", "b"] {
        p.add_pack(id, "One.zip");
        p.enable(id).await;
        p.launch(id).await;
    }
    p.play("a", "resourcePacks:[]\n");
    p.launch("b").await;
    p.play("b", "resourcePacks:[\"One.zip\"]\n");
    p.launch("b").await;
    p.launch("a").await;
    for id in ["a", "b"] {
        assert!(
            p.options(id).contains("resourcePacks:[\"One.zip\"]"),
            "{id}"
        );
    }
}

#[tokio::test]
async fn packs_for_another_series_and_broken_files_are_not_copied() {
    let p = Profile::new(&["a", "b"]);
    for name in ["Modernity-2.9.zip", "Modernity-2.8.zip"] {
        p.add_pack("a", name);
        let series = if name.contains("2.9") { "2.9" } else { "2.8" };
        let receipt = p.file(
            "a",
            &format!("persistent-minecraft/.industrialis-content/resourcepacks/{name}.json"),
        );
        write_json(
            &receipt,
            &json!({"project": "Modernity", "release": "weekly", "url": name,
                "archive_sha256": "", "pack_series": series}),
        )
        .unwrap();
    }
    std::fs::write(p.file("a", ".minecraft/resourcepacks/partial.zip"), "PK").unwrap();
    p.play(
        "a",
        "resourcePacks:[\"Modernity-2.9.zip\",\"Modernity-2.8.zip\"]\n",
    );
    p.enable("a").await;
    p.enable("b").await;
    let report = p.launch("b").await;
    assert_eq!(report.packs, ["Modernity-2.8.zip"]);
    assert_eq!(report.warnings.len(), 1);
    assert!(report.warnings[0].contains("partial.zip"));
    assert!(p
        .options("b")
        .contains("resourcePacks:[\"Modernity-2.8.zip\"]"));
    // B lacking the 2.9 pack is not the same as the player turning it off.
    p.launch("a").await;
    assert!(p.options("a").contains("Modernity-2.9.zip"));
}

#[tokio::test]
async fn nei_binds_and_launcher_overrides_are_updated_in_place() {
    let p = Profile::new(&["a", "b"]);
    let nei = ".minecraft/config/NEI/client.cfg";
    for id in ["a", "b"] {
        std::fs::create_dir_all(p.file(id, ".minecraft/config/NEI")).unwrap();
        p.play(id, "key_jump:57\n");
    }
    std::fs::write(
        p.file("a", nei),
        "#NEI\r\ncheckUpdates=false\r\nkeys.gui.recipe=20\r\n",
    )
    .unwrap();
    std::fs::write(
        p.file("b", nei),
        "checkUpdates=true\nkeys\n{\n\t#Show recipes\n\tgui\n\t{\n\t\trecipe=19\n\t\tusage=22\n\t}\n}\nworld\n{\n\trecipe=5\n}\n",
    )
    .unwrap();
    let overlay = p.file("b", "persistent-minecraft/options.txt");
    std::fs::create_dir_all(overlay.parent().unwrap()).unwrap();
    std::fs::write(&overlay, "key_jump:1\ngamma:1.0\n").unwrap();
    p.enable("a").await;
    p.enable("b").await;
    p.launch("b").await;
    assert_eq!(
        std::fs::read_to_string(p.file("b", nei)).unwrap(),
        "checkUpdates=true\nkeys\n{\n\t#Show recipes\n\tgui\n\t{\n\t\trecipe=20\n\t\tusage=22\n\t}\n}\nworld\n{\n\trecipe=5\n}\n"
    );
    assert_eq!(p.options("b"), "key_jump:57\ngamma:1.0\n");
    p.launch("a").await;
    // Binds the pack version does not list are not added to its config.
    assert_eq!(
        std::fs::read_to_string(p.file("a", nei)).unwrap(),
        "#NEI\r\ncheckUpdates=false\r\nkeys.gui.recipe=20\r\n"
    );
}

#[tokio::test]
async fn a_damaged_shared_document_is_kept_and_leaves_the_game_files_alone() {
    let p = Profile::new(&["a", "b"]);
    p.play("a", "key_jump:57\n");
    p.play("b", "key_jump:1\n");
    p.enable("a").await;
    p.enable("b").await;
    std::fs::write(p.paths.instance_sync_path(), "{broken").unwrap();
    let settings = load_instance_settings(&p.paths, "b").await.unwrap();
    assert!(before_launch(&p.paths, "b", &settings).await.is_err());
    assert_eq!(p.options("b"), "key_jump:1\n");
    assert_eq!(
        std::fs::read(p.paths.instance_sync_path()).unwrap(),
        b"{broken"
    );
}

#[test]
fn option_lines_keep_their_bytes_line_endings_and_unknown_content() {
    let raw = b"lang:en_US\r\nkey_caf\xe9:12\r\nkey_a:1\r\nkey_modern:key.keyboard.a\r\nlast:1";
    assert_eq!(parse_binds(raw), Binds::from([("a".into(), "1".into())]));
    let values = Binds::from([
        ("key_a".into(), "2:SHIFT".into()),
        ("key_b".into(), "3".into()),
    ]);
    assert_eq!(
        set_options(raw, &values),
        b"lang:en_US\r\nkey_caf\xe9:12\r\nkey_a:2:SHIFT\r\nkey_modern:key.keyboard.a\r\nlast:1\r\nkey_b:3\r\n"
    );
}
