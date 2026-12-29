use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha1::{Digest, Sha1};
use steam_cm::emsg::{
    K_EMSG_CLIENT_GAMES_PLAYED, K_EMSG_CLIENT_GET_USER_STATS, K_EMSG_CLIENT_GET_USER_STATS_RESPONSE,
    K_EMSG_CLIENT_STORE_USER_STATS2, K_EMSG_CLIENT_STORE_USER_STATS_RESPONSE,
};
use steam_protos::{
    c_msg_client_games_played::GamePlayed, c_msg_client_get_user_stats_response::AchievementBlocks,
    c_msg_client_store_user_stats2, CMsgClientGamesPlayed, CMsgClientGetUserStats, CMsgClientGetUserStatsResponse,
    CMsgClientStoreUserStats2, CMsgClientStoreUserStatsResponse, CPlayerGetGameAchievementsRequest,
    CPlayerGetGameAchievementsResponse, CPlayerGetUserAchievementsRequest, CPlayerGetUserAchievementsResponse,
};
use steam_session::{LoggedOnSession, SessionError};
use steam_vdf::Vdf;

use crate::model::{Achievement, AppId};
use crate::paths;

const ERESULT_OK: i32 = 1;

const PLAYING_DELAY: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AchievementDef {
    pub stat_id: u32,
    pub bit: u32,
    pub internal_name: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug)]
pub enum SetError {
    Session(SessionError),

    Refused(String),
}

impl SetError {
    pub fn message(&self) -> String {
        match self {
            SetError::Refused(message) => message.clone(),
            SetError::Session(SessionError::ServiceMethodFailed { eresult, .. }) => {
                format!("Steam could not handle this change (error {eresult}).")
            }
            SetError::Session(SessionError::Timeout) => "Steam did not answer in time. Try again.".to_string(),
            SetError::Session(_) => "Lost the connection to Steam. Check your internet.".to_string(),
        }
    }

    pub fn dead(&self) -> bool {
        matches!(self, SetError::Session(error) if crate::library::session_dead(error))
    }
}

pub fn load_error(error: &SessionError) -> String {
    match error {
        SessionError::ServiceMethodFailed { eresult, .. } => {
            format!("Steam could not load the achievements (error {eresult}).")
        }
        SessionError::Timeout => "Steam did not answer in time. Try again.".to_string(),
        _ => "Lost the connection to Steam. Check your internet.".to_string(),
    }
}

pub async fn fetch(session: &mut LoggedOnSession, steam_id: u64, app_id: AppId) -> Result<Vec<Achievement>, SessionError> {
    let request = CPlayerGetGameAchievementsRequest {
        appid: Some(app_id.0),
        language: Some("english".to_string()),
        hash_only: Some(false),
    };
    let schema: CPlayerGetGameAchievementsResponse = session
        .call_service_method("Player.GetGameAchievements#1", &request)
        .await?;
    if schema.achievements.is_empty() {
        return Ok(Vec::new());
    }
    let user_request = CPlayerGetUserAchievementsRequest {
        steamid: Some(steam_id),
        appid: Some(app_id.0),
    };
    let user: CPlayerGetUserAchievementsResponse = session
        .call_service_method("Player.GetUserAchievements#1", &user_request)
        .await?;
    Ok(build_achievements(app_id, &schema, &user))
}

fn build_achievements(
    app_id: AppId,
    schema: &CPlayerGetGameAchievementsResponse,
    user: &CPlayerGetUserAchievementsResponse,
) -> Vec<Achievement> {
    let mut unlocks: HashMap<u32, (bool, u64)> = HashMap::new();
    for item in &user.achievements {
        let Some(key) = item.internal_key else {
            continue;
        };
        unlocks.insert(key, (item.unlocked.unwrap_or(false), item.unlock_time.unwrap_or(0) as u64));
    }
    let dir = paths::achievement_icon_dir();
    let mut list = Vec::with_capacity(schema.achievements.len());
    for item in &schema.achievements {
        let Some(internal_name) = item
            .internal_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let (unlocked, unlock_time) = item
            .internal_key
            .and_then(|key| unlocks.get(&key))
            .copied()
            .unwrap_or((false, 0));
        let hidden = item.hidden.unwrap_or(false);
        let archived = item.archived.unwrap_or(false);
        let real_name = item
            .localized_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| internal_name.to_string());
        let real_desc = item
            .localized_desc
            .as_deref()
            .map(str::trim)
            .filter(|desc| !desc.is_empty())
            .map(str::to_string)
            .unwrap_or_default();

        let (name, description) = if hidden && !unlocked {
            (
                "Hidden achievement".to_string(),
                "Unlock this achievement to see what it is.".to_string(),
            )
        } else {
            (real_name, real_desc)
        };
        let color_url = item.icon.as_deref().and_then(|raw| icon_url(app_id, raw));
        let gray_url = item
            .icon_gray
            .as_deref()
            .and_then(|raw| icon_url(app_id, raw))
            .or_else(|| color_url.clone());
        let cached_icon = |gray: bool| -> Option<String> {
            let path = icon_cache_path(&dir, app_id, internal_name, gray);
            non_empty_file(&path).then(|| path.to_string_lossy().into_owned())
        };
        let icon_path = cached_icon(false);
        let icon_gray_path = cached_icon(true);
        let global_percent = item
            .player_percent_unlocked
            .as_deref()
            .and_then(|value| value.trim().parse::<f32>().ok())
            .filter(|value| *value >= 0.0);
        list.push(Achievement {
            internal_name: internal_name.to_string(),
            name,
            description,
            hidden,
            archived,
            group_id: item.groupid.unwrap_or(0),
            global_percent,
            unlocked,
            unlock_time,
            icon_path,
            icon_gray_path,
            icon_url: color_url,
            icon_gray_url: gray_url,
        });
    }
    list
}

fn icon_url(app_id: AppId, raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with("https://") || raw.starts_with("http://") {
        return Some(raw.to_string());
    }
    if let Some(rest) = raw.strip_prefix("//") {
        return Some(format!("https://{rest}"));
    }
    if raw.starts_with('/') {
        return Some(format!("https://cdn.cloudflare.steamstatic.com{raw}"));
    }
    if raw.contains('/') {
        return Some(format!("https://cdn.cloudflare.steamstatic.com/{raw}"));
    }
    Some(format!(
        "https://cdn.cloudflare.steamstatic.com/steamcommunity/public/images/apps/{}/{raw}",
        app_id.0
    ))
}

pub(crate) fn icon_cache_path(dir: &Path, app_id: AppId, internal_name: &str, gray: bool) -> PathBuf {
    let mut hasher = Sha1::new();
    hasher.update(internal_name.as_bytes());
    let digest = hex::encode(hasher.finalize());
    let look = if gray { "gray" } else { "color" };
    dir.join(format!("{}-{}-{look}.img", app_id.0, &digest[..16]))
}

pub(crate) struct IconTask {
    pub internal_name: String,

    pub color_path: Option<String>,

    pub color_download: Option<(String, PathBuf)>,
    pub gray_path: Option<String>,
    pub gray_download: Option<(String, PathBuf)>,
}

fn non_empty_file(path: &Path) -> bool {
    std::fs::metadata(path).map(|meta| meta.is_file() && meta.len() > 0).unwrap_or(false)
}

fn plan_icon(
    dir: &Path,
    app_id: AppId,
    internal_name: &str,
    gray: bool,
    url: Option<&str>,
) -> (Option<String>, Option<(String, PathBuf)>) {
    let path = icon_cache_path(dir, app_id, internal_name, gray);
    if non_empty_file(&path) {
        return (Some(path.to_string_lossy().into_owned()), None);
    }
    match url.map(str::trim).filter(|url| !url.is_empty()) {
        Some(url) => (None, Some((url.to_string(), path))),
        None => (None, None),
    }
}

pub(crate) fn plan_icons(dir: &Path, app_id: AppId, achievements: &[Achievement]) -> Vec<IconTask> {
    let mut tasks = Vec::new();
    for achievement in achievements {
        let (color_path, color_download) =
            plan_icon(dir, app_id, &achievement.internal_name, false, achievement.icon_url.as_deref());
        let (gray_path, gray_download) = plan_icon(
            dir,
            app_id,
            &achievement.internal_name,
            true,
            achievement.icon_gray_url.as_deref().or(achievement.icon_url.as_deref()),
        );
        let same = color_path == achievement.icon_path && gray_path == achievement.icon_gray_path;
        let empty = color_path.is_none()
            && color_download.is_none()
            && gray_path.is_none()
            && gray_download.is_none();
        if same || (empty && achievement.icon_path.is_none() && achievement.icon_gray_path.is_none()) {
            continue;
        }
        tasks.push(IconTask {
            internal_name: achievement.internal_name.clone(),
            color_path,
            color_download,
            gray_path,
            gray_download,
        });
    }
    tasks
}

pub(crate) async fn download_icon(http: &reqwest::Client, url: &str, path: &Path) -> Option<String> {
    let bytes = crate::art::fetch(http, url).await?;
    if bytes.is_empty() {
        return None;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }

    static NEXT_TEMP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let temp = path.with_extension(format!(
        "img-tmp-{}-{}",
        std::process::id(),
        NEXT_TEMP.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    if std::fs::write(&temp, &bytes).is_err() {
        let _ = std::fs::remove_file(&temp);
        return None;
    }
    if std::fs::rename(&temp, path).is_err() {

        let _ = std::fs::remove_file(path);
        if std::fs::rename(&temp, path).is_err() {
            let _ = std::fs::remove_file(&temp);
            return None;
        }
    }
    Some(path.to_string_lossy().into_owned())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayingGame {
    pub game_id: u64,
    pub name: String,
    pub process_id: Option<u32>,
}

pub(crate) async fn send_presence(session: &mut LoggedOnSession, game: Option<&PlayingGame>) -> Result<(), SessionError> {
    let games_played = match game {
        Some(game) => vec![GamePlayed {
            game_id: Some(game.game_id),
            game_extra_info: (!game.name.is_empty()).then(|| game.name.clone()),
            process_id: game.process_id,
            ..Default::default()
        }],
        None => Vec::new(),
    };
    let message = CMsgClientGamesPlayed {
        games_played,
        ..Default::default()
    };
    session.send_message(K_EMSG_CLIENT_GAMES_PLAYED, &message).await
}

struct LegacyStats {
    response: CMsgClientGetUserStatsResponse,
    crc_stats: u32,
    blocks: Vec<AchievementBlocks>,
}

pub async fn set_unlocked(
    session: &mut LoggedOnSession,
    steam_id: u64,
    app_id: AppId,
    internal_name: &str,
    unlocked: bool,
    running: Option<&PlayingGame>,
) -> Result<u64, SetError> {
    let target = PlayingGame {
        game_id: app_id.0 as u64,
        name: String::new(),
        process_id: None,
    };
    let target_is_running = running.is_some_and(|game| game.game_id == target.game_id);
    let mut marked = target_is_running;
    let outcome = set_unlocked_step(session, steam_id, app_id, internal_name, unlocked, &mut marked, &target).await;
    if marked && !target_is_running {

        let _ = send_presence(session, running).await;
    }
    outcome
}

async fn set_unlocked_step(
    session: &mut LoggedOnSession,
    steam_id: u64,
    app_id: AppId,
    internal_name: &str,
    unlocked: bool,
    marked: &mut bool,
    target: &PlayingGame,
) -> Result<u64, SetError> {
    let stats = load_legacy_stats(session, steam_id, app_id, marked, target).await?;
    let schema = stats
        .response
        .schema
        .as_ref()
        .map(|bytes| bytes.to_vec())
        .unwrap_or_default();
    let defs = parse_schema(&schema);
    let Some(def) = defs
        .iter()
        .find(|def| def.internal_name.eq_ignore_ascii_case(internal_name))
    else {
        return Err(SetError::Refused(
            "This achievement cannot be changed. Steam did not send its stats schema.".to_string(),
        ));
    };
    if def.bit >= 32 {
        return Err(SetError::Refused("This achievement cannot be changed.".to_string()));
    }
    let mask = 1u32 << def.bit;
    let current = current_bits(&stats, def.stat_id);
    if ((current & mask) != 0) == unlocked {
        let existing = stats
            .blocks
            .iter()
            .find(|block| block.achievement_id == Some(def.stat_id))
            .and_then(|block| block.unlock_time.get(def.bit as usize).copied())
            .unwrap_or(0);
        return Ok(if unlocked { existing as u64 } else { 0 });
    }
    let new_value = next_stat_value(current, def.bit, unlocked);

    let mut values: BTreeMap<u32, u32> = BTreeMap::new();
    for stat in &stats.response.stats {
        if let Some(id) = stat.stat_id {
            values.insert(id, stat.stat_value.unwrap_or(0));
        }
    }
    values.insert(def.stat_id, new_value);

    let game_id = app_id.0 as u64;
    let store = CMsgClientStoreUserStats2 {
        game_id: Some(game_id),
        settor_steam_id: Some(steam_id),
        settee_steam_id: Some(steam_id),
        crc_stats: Some(stats.crc_stats),
        explicit_reset: Some(false),
        stats: values
            .into_iter()
            .map(|(stat_id, stat_value)| c_msg_client_store_user_stats2::Stats {
                stat_id: Some(stat_id),
                stat_value: Some(stat_value),
            })
            .collect(),
    };

    if !*marked {
        send_presence(session, Some(target)).await.map_err(SetError::Session)?;
        *marked = true;
    }
    let result = session
        .call_message_loose(
            K_EMSG_CLIENT_STORE_USER_STATS2,
            K_EMSG_CLIENT_STORE_USER_STATS_RESPONSE,
            Some(app_id.0),
            &store,
            |reply: &CMsgClientStoreUserStatsResponse| reply.game_id.map_or(true, |id| id == game_id),
        )
        .await;
    let response = result.map_err(SetError::Session)?;

    let eresult = response.eresult.unwrap_or(0);
    let failed_ours = response
        .stats_failed_validation
        .iter()
        .any(|failed| failed.stat_id == Some(def.stat_id));
    if eresult != ERESULT_OK || failed_ours {
        return Err(SetError::Refused(store_refused(eresult, unlocked)));
    }
    if response.stats_out_of_date.unwrap_or(false) {
        return Err(SetError::Refused(
            "Steam's achievement data changed. Refresh the list and try again.".to_string(),
        ));
    }
    if unlocked {
        Ok(crate::library::unix_now().max(1))
    } else {
        Ok(0)
    }
}

fn next_stat_value(current: u32, bit: u32, unlocked: bool) -> u32 {
    let mask = 1u32 << bit;
    if unlocked {
        current | mask
    } else {
        current & !mask
    }
}

fn current_bits(stats: &LegacyStats, stat_id: u32) -> u32 {
    if let Some(stat) = stats
        .response
        .stats
        .iter()
        .find(|stat| stat.stat_id == Some(stat_id))
    {
        return stat.stat_value.unwrap_or(0);
    }
    let mut bits = 0u32;
    if let Some(block) = stats
        .blocks
        .iter()
        .find(|block| block.achievement_id == Some(stat_id))
    {
        for (pos, time) in block.unlock_time.iter().enumerate().take(32) {
            if *time != 0 {
                bits |= 1 << pos;
            }
        }
    }
    bits
}

fn store_refused(eresult: i32, unlocked: bool) -> String {
    match eresult {

        8 | 15 if unlocked => {
            "Steam refused this change. The achievement may belong to DLC you do not own, or to an archived set."
                .to_string()
        }
        8 | 15 => "Steam refused this change.".to_string(),
        21 => "Steam blocked this change for this account.".to_string(),
        other => format!("Steam could not save this achievement (error {other})."),
    }
}

async fn get_legacy_stats(
    session: &mut LoggedOnSession,
    steam_id: u64,
    app_id: AppId,
) -> Result<CMsgClientGetUserStatsResponse, SessionError> {
    let game_id = app_id.0 as u64;
    let request = CMsgClientGetUserStats {
        game_id: Some(game_id),
        crc_stats: Some(0),
        schema_local_version: None,
        steam_id_for_user: Some(steam_id),
    };
    session
        .call_message_loose(
            K_EMSG_CLIENT_GET_USER_STATS,
            K_EMSG_CLIENT_GET_USER_STATS_RESPONSE,
            Some(app_id.0),
            &request,
            |reply: &CMsgClientGetUserStatsResponse| reply.game_id.map_or(true, |id| id == game_id),
        )
        .await
}

async fn load_legacy_stats(
    session: &mut LoggedOnSession,
    steam_id: u64,
    app_id: AppId,
    marked: &mut bool,
    target: &PlayingGame,
) -> Result<LegacyStats, SetError> {
    let mut response = get_legacy_stats(session, steam_id, app_id)
        .await
        .map_err(SetError::Session)?;
    if response.eresult.unwrap_or(0) != ERESULT_OK {
        if !*marked {
            send_presence(session, Some(target)).await.map_err(SetError::Session)?;
            *marked = true;
            tokio::time::sleep(PLAYING_DELAY).await;
        }
        response = get_legacy_stats(session, steam_id, app_id)
            .await
            .map_err(SetError::Session)?;
    }
    if response.eresult.unwrap_or(0) != ERESULT_OK {
        return Err(SetError::Refused(
            "Steam did not send the stats of this game. Try again later.".to_string(),
        ));
    }
    Ok(LegacyStats {
        crc_stats: response.crc_stats.unwrap_or(0),
        blocks: response.achievement_blocks.clone(),
        response,
    })
}

pub(crate) fn parse_schema(schema: &[u8]) -> Vec<AchievementDef> {
    let Ok(root) = steam_vdf::parse_binary(schema) else {
        return Vec::new();
    };
    let Some(stats) = find_stats(&root) else {
        return Vec::new();
    };
    let Some(entries) = stats.as_obj() else {
        return Vec::new();
    };
    let mut defs = Vec::new();
    for (stat_key, stat_value) in entries {
        let Ok(stat_id) = stat_key.parse::<u32>() else {
            continue;
        };
        let Some(bits) = stat_value.get("bits").and_then(Vdf::as_obj) else {
            continue;
        };
        for (bit_key, bit_value) in bits {
            let Ok(bit) = bit_key.parse::<u32>() else {
                continue;
            };
            let Some(internal_name) = bit_value
                .get("name")
                .and_then(Vdf::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
            else {
                continue;
            };
            let display = bit_value.get("display");
            defs.push(AchievementDef {
                stat_id,
                bit,
                internal_name: internal_name.to_string(),
                display_name: display.and_then(|node| localized(node, "name")),
                description: display.and_then(|node| localized(node, "desc")),
            });
        }
    }
    defs
}

fn find_stats(root: &Vdf) -> Option<&Vdf> {
    if let Some(stats) = root.get("stats") {
        return Some(stats);
    }
    let entries = root.as_obj()?;
    for (_, value) in entries {
        if let Some(stats) = value.get("stats") {
            return Some(stats);
        }
    }
    let top_level_stats = entries
        .iter()
        .any(|(key, value)| key.parse::<u32>().is_ok() && value.get("bits").is_some());
    if top_level_stats {
        return Some(root);
    }
    None
}

fn localized(node: &Vdf, key: &str) -> Option<String> {
    let field = node.get(key)?;
    if let Some(text) = field.as_str() {
        let text = text.trim();
        return (!text.is_empty()).then(|| text.to_string());
    }
    let entries = field.as_obj()?;
    if let Some(english) = entries
        .iter()
        .find(|(language, _)| language.eq_ignore_ascii_case("english"))
        .and_then(|(_, value)| value.as_str())
    {
        let english = english.trim();
        if !english.is_empty() {
            return Some(english.to_string());
        }
    }
    entries
        .iter()
        .filter_map(|(_, value)| value.as_str())
        .map(str::trim)
        .find(|text| !text.is_empty())
        .map(str::to_string)
}

use super::*;

impl Actor {

    pub(crate) async fn on_achievements_load(&mut self, app_id: AppId) {
        let snapshot = match self.ach_snapshots.get(&app_id) {
            Some(existing) => {
                let mut copy = existing.clone();
                copy.loading = true;
                copy.error = None;
                copy
            }
            None => AchievementsSnapshot {
                app_id,
                loading: true,
                error: None,
                achievements: Vec::new(),
                updated_unix: 0,
            },
        };
        self.ach_snapshots.insert(app_id, snapshot.clone());
        self.emit(Event::Achievements(snapshot)).await;
        let running_this = matches!(&self.ach_running, Some(AchJob::Load(id)) if *id == app_id);

        self.pending_ach.retain(|job| match job {
            AchJob::Load(id) => *id == app_id,
            AchJob::Set { .. } | AchJob::Presence { .. } => true,
        });
        let queued = self
            .pending_ach
            .iter()
            .any(|job| matches!(job, AchJob::Load(id) if *id == app_id));
        if !queued && !running_this {
            self.pending_ach.push_back(AchJob::Load(app_id));
            self.start_ach_job();
        }
    }

    pub(crate) async fn on_achievement_set(&mut self, app_id: AppId, internal_name: String, unlocked: bool) {
        if self.account.is_none() {
            return;
        }

        if !self.developer_mode {
            self.emit(Event::AchievementSet {
                app_id,
                internal_name,
                unlocked,
                failed: Some("Developer mode is off. Turn it on in Settings to change achievements.".to_string()),
            })
            .await;
            return;
        }

        if self.read_only {
            self.emit(Event::AchievementSet {
                app_id,
                internal_name,
                unlocked,
                failed: Some("Read-only mode is on. Turn it off in Settings to change achievements.".to_string()),
            })
            .await;
            return;
        }

        if update_pending_ach(&mut self.pending_ach, app_id, &internal_name, unlocked) {
            return;
        }
        if self.pending_ach.len() >= 64 {
            self.emit(Event::AchievementSet {
                app_id,
                internal_name,
                unlocked,
                failed: Some("Too many changes are waiting. Try again in a moment.".to_string()),
            })
            .await;
            return;
        }
        let running = self.running_presence();
        self.pending_ach.push_back(AchJob::Set { app_id, internal_name, unlocked, running });
        self.start_ach_job();
    }

    pub(crate) fn running_presence(&self) -> Option<PlayingGame> {
        let running = self.running.as_ref()?;
        Some(PlayingGame {
            game_id: running.session.app_id.0 as u64,
            name: self.game_name(running.session.app_id),
            process_id: Some(running.child.id()),
        })
    }

    pub(crate) fn enqueue_presence(&mut self, game: Option<PlayingGame>) {
        if self.account.is_none() {
            return;
        }
        self.pending_ach.push_back(AchJob::Presence { game });
    }

    pub(crate) fn queue_presence(&mut self, game: Option<PlayingGame>) {
        self.enqueue_presence(game);
        self.start_ach_job();
    }

    pub(crate) fn start_ach_job(&mut self) {
        if self.ach_task.is_some() || self.session_held() {
            return;
        }
        let Some(job) = self.pending_ach.pop_front() else {
            return;
        };
        let Some(session) = self.session.take() else {
            self.pending_ach.push_front(job);
            return;
        };
        let steam_id = self.account.as_ref().map(|account| account.steam_id).unwrap_or(0);
        self.ach_running = Some(job.clone());
        self.ach_task = Some(Box::pin(run_ach_job(session, steam_id, job)));
    }

    pub(crate) async fn on_ach_end(&mut self, end: AchEnd) {
        self.ach_task = None;
        self.ach_running = None;
        let friends_changed = self.apply_pushes(end.pushes);
        if end.dead || end.session.is_none() {
            self.session = None;
            self.on_dead_connection();
        } else if let Some(session) = end.session {
            self.session = Some(session);
        }
        if friends_changed {
            self.emit_friends().await;
        }
        match end.outcome {
            AchOutcome::Loaded { app_id, result } => {
                let mut start_icons = false;
                let snapshot = self
                    .ach_snapshots
                    .entry(app_id)
                    .or_insert_with(|| AchievementsSnapshot {
                        app_id,
                        loading: false,
                        error: None,
                        achievements: Vec::new(),
                        updated_unix: 0,
                    });
                snapshot.loading = false;
                let had_snapshot = snapshot.updated_unix != 0 && !snapshot.achievements.is_empty();
                let before: Vec<String> = snapshot
                    .achievements
                    .iter()
                    .filter(|achievement| achievement.unlocked)
                    .map(|achievement| achievement.internal_name.clone())
                    .collect();
                let mut fresh_achievements: Vec<String> = Vec::new();
                match result {
                    Ok(list) => {
                        start_icons = !list.is_empty();
                        if had_snapshot {
                            fresh_achievements = list
                                .iter()
                                .filter(|achievement| achievement.unlocked && !before.contains(&achievement.internal_name))
                                .map(|achievement| achievement.name.clone())
                                .collect();
                        }
                        snapshot.achievements = list;
                        snapshot.error = None;
                        snapshot.updated_unix = library::unix_now();
                    }
                    Err(error) => snapshot.error = Some(achievements::load_error(&error)),
                }
                let snapshot = snapshot.clone();
                self.emit(Event::Achievements(snapshot)).await;
                for name in fresh_achievements {
                    let game = self.game_name(app_id);
                    self.notify(
                        NotificationKind::Achievement,
                        format!("Achievement unlocked: {name}"),
                        format!("{game} · {name}"),
                    )
                    .await;
                }
                if start_icons {
                    self.start_ach_icons(app_id);
                }
            }
            AchOutcome::Saved { app_id, internal_name, unlocked, unlock_time } => {
                let mut updated = None;
                if let Some(snapshot) = self.ach_snapshots.get_mut(&app_id) {
                    if let Some(achievement) = snapshot
                        .achievements
                        .iter_mut()
                        .find(|achievement| achievement.internal_name == internal_name)
                    {
                        achievement.unlocked = unlocked;
                        achievement.unlock_time = unlock_time;
                        snapshot.updated_unix = library::unix_now();
                    }
                    updated = Some(snapshot.clone());
                }
                if let Some(snapshot) = updated {
                    self.emit(Event::Achievements(snapshot)).await;
                }
                self.emit(Event::AchievementSet {
                    app_id,
                    internal_name: internal_name.clone(),
                    unlocked,
                    failed: None,
                })
                .await;
                if unlocked {
                    let name = self
                        .ach_snapshots
                        .get(&app_id)
                        .and_then(|snapshot| {
                            snapshot
                                .achievements
                                .iter()
                                .find(|achievement| achievement.internal_name == internal_name)
                                .map(|achievement| achievement.name.clone())
                        })
                        .unwrap_or_else(|| internal_name.clone());
                    let game = self.game_name(app_id);
                    self.notify(
                        NotificationKind::Achievement,
                        format!("Achievement unlocked: {name}"),
                        format!("{game} · {name}"),
                    )
                    .await;
                }
            }
            AchOutcome::SaveFailed { app_id, internal_name, unlocked, message } => {
                self.emit(Event::AchievementSet {
                    app_id,
                    internal_name,
                    unlocked,
                    failed: Some(message),
                })
                .await;
            }
            AchOutcome::Presence => {}
        }
        self.resume_pending().await;
    }

    pub(crate) fn start_ach_icons(&mut self, app_id: AppId) {
        if self.ach_icons_task.is_some() {
            self.ach_icons_wanted = Some(app_id);
            return;
        }
        let Some(snapshot) = self.ach_snapshots.get(&app_id) else {
            return;
        };
        let tasks = achievements::plan_icons(&paths::achievement_icon_dir(), app_id, &snapshot.achievements);
        if tasks.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::unbounded_channel();
        let http = self.art_http.clone();
        self.ach_icons_task = Some(Box::pin(async move {
            for task in tasks {
                let mut color = task.color_path;
                if let Some((url, path)) = task.color_download {
                    color = achievements::download_icon(&http, &url, &path).await;
                }
                let mut gray = task.gray_path;
                if let Some((url, path)) = task.gray_download {
                    gray = achievements::download_icon(&http, &url, &path).await;
                }
                if tx.send((app_id, task.internal_name, color, gray)).is_err() {
                    break;
                }
            }
        }));
        self.ach_icons_rx = Some(rx);
    }

    pub(crate) async fn apply_ach_icon(&mut self, message: AchIconMsg) {
        let (app_id, internal_name, icon_path, icon_gray_path) = message;
        let mut updated = None;
        if let Some(snapshot) = self.ach_snapshots.get_mut(&app_id) {
            if let Some(achievement) = snapshot
                .achievements
                .iter_mut()
                .find(|achievement| achievement.internal_name == internal_name)
            {
                achievement.icon_path = icon_path;
                achievement.icon_gray_path = icon_gray_path;
                updated = Some(snapshot.clone());
            }
        }
        if let Some(snapshot) = updated {
            self.emit(Event::Achievements(snapshot)).await;
        }
    }

    pub(crate) async fn on_ach_icons(&mut self, message: Option<AchIconMsg>) {
        match message {
            Some(message) => self.apply_ach_icon(message).await,
            None => {
                self.ach_icons_task = None;
                self.ach_icons_rx = None;
                if let Some(next) = self.ach_icons_wanted.take() {
                    self.start_ach_icons(next);
                }
            }
        }
    }

    pub(crate) async fn on_ach_icons_job(&mut self) {

        let mut pending = Vec::new();
        if let Some(rx) = self.ach_icons_rx.as_mut() {
            while let Ok(message) = rx.try_recv() {
                pending.push(message);
            }
        }
        self.ach_icons_task = None;
        self.ach_icons_rx = None;
        for message in pending {
            self.apply_ach_icon(message).await;
        }
        if let Some(next) = self.ach_icons_wanted.take() {
            self.start_ach_icons(next);
        }
    }

    pub(crate) fn queue_achievements_refresh(&mut self, app_id: AppId) {
        if self.account.is_none() || !self.ach_snapshots.contains_key(&app_id) {
            return;
        }
        let queued = self
            .pending_ach
            .iter()
            .any(|job| matches!(job, AchJob::Load(id) if *id == app_id));
        if !queued {
            self.pending_ach.push_back(AchJob::Load(app_id));
        }
        self.start_ach_job();
    }
}

pub(crate) type AchFuture = Pin<Box<dyn Future<Output = AchEnd> + Send>>;

pub(crate) type AchIconsFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

#[derive(Debug, Clone)]
pub(crate) enum AchJob {
    Load(AppId),
    Set {
        app_id: AppId,
        internal_name: String,
        unlocked: bool,
        running: Option<PlayingGame>,
    },
    Presence { game: Option<PlayingGame> },
}

fn update_pending_ach(
    pending: &mut std::collections::VecDeque<AchJob>,
    app_id: AppId,
    internal_name: &str,
    unlocked: bool,
) -> bool {
    for job in pending.iter_mut() {
        if let AchJob::Set {
            app_id: queued_app,
            internal_name: queued_name,
            unlocked: queued_unlocked,
            ..
        } = job
        {
            if *queued_app == app_id && queued_name == internal_name {
                *queued_unlocked = unlocked;
                return true;
            }
        }
    }
    false
}

pub(crate) struct AchEnd {
    session: Option<LoggedOnSession>,
    outcome: AchOutcome,
    pushes: Vec<RawMessage>,
    dead: bool,
}

pub(crate) enum AchOutcome {
    Loaded {
        app_id: AppId,
        result: Result<Vec<Achievement>, SessionError>,
    },
    Saved {
        app_id: AppId,
        internal_name: String,
        unlocked: bool,
        unlock_time: u64,
    },
    SaveFailed {
        app_id: AppId,
        internal_name: String,
        unlocked: bool,
        message: String,
    },

    Presence,
}

pub(crate) type AchIconMsg = (AppId, String, Option<String>, Option<String>);

pub(crate) async fn run_ach_job(mut session: LoggedOnSession, steam_id: u64, job: AchJob) -> AchEnd {
    match job {
        AchJob::Load(app_id) => {
            let result = achievements::fetch(&mut session, steam_id, app_id).await;
            let dead = matches!(&result, Err(error) if library::session_dead(error));
            let pushes = session.take_unsolicited();
            AchEnd {
                session: if dead { None } else { Some(session) },
                outcome: AchOutcome::Loaded { app_id, result },
                pushes,
                dead,
            }
        }
        AchJob::Set { app_id, internal_name, unlocked, running } => {
            let result = achievements::set_unlocked(
                &mut session,
                steam_id,
                app_id,
                &internal_name,
                unlocked,
                running.as_ref(),
            )
            .await;
            let dead = matches!(&result, Err(error) if error.dead());
            let pushes = session.take_unsolicited();
            let outcome = match result {
                Ok(unlock_time) => AchOutcome::Saved { app_id, internal_name, unlocked, unlock_time },
                Err(error) => AchOutcome::SaveFailed { app_id, internal_name, unlocked, message: error.message() },
            };
            AchEnd {
                session: if dead { None } else { Some(session) },
                outcome,
                pushes,
                dead,
            }
        }
        AchJob::Presence { game } => {
            let result = achievements::send_presence(&mut session, game.as_ref()).await;
            let dead = matches!(&result, Err(error) if library::session_dead(error));
            let pushes = session.take_unsolicited();
            AchEnd {
                session: if dead { None } else { Some(session) },
                outcome: AchOutcome::Presence,
                pushes,
                dead,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use steam_protos::{
        c_player_get_game_achievements_response as game_ach, c_player_get_user_achievements_response as user_ach,
    };

    fn synthetic_schema() -> Vec<u8> {
        let mut data = Vec::new();
        data.push(0x00);
        data.push(0x00);
        data.push(0x00);
        data.extend_from_slice(b"stats\0");
        data.push(0x00);
        data.extend_from_slice(b"4\0");
        data.push(0x00);
        data.extend_from_slice(b"bits\0");
        for (bit, name, display) in [(0u8, "ACH_FIRST", "First!"), (1, "ACH_SECOND", "Second!")] {
            data.push(0x00);
            data.extend_from_slice(format!("{bit}\0").as_bytes());
            data.push(0x01);
            data.extend_from_slice(b"name\0");
            data.extend_from_slice(name.as_bytes());
            data.push(0);
            data.push(0x00);
            data.extend_from_slice(b"display\0");
            data.push(0x00);
            data.extend_from_slice(b"name\0");
            data.push(0x01);
            data.extend_from_slice(b"english\0");
            data.extend_from_slice(display.as_bytes());
            data.push(0);
            data.push(0x08);
            data.push(0x00);
            data.extend_from_slice(b"desc\0");
            data.push(0x01);
            data.extend_from_slice(b"english\0");
            data.extend_from_slice(format!("Do {name}").as_bytes());
            data.push(0);
            data.push(0x08);
            data.push(0x08);
            data.push(0x08);
        }
        data.push(0x08);
        data.push(0x08);
        data.push(0x08);
        data.push(0x08);
        data
    }

    #[test]
    fn a_second_change_updates_the_waiting_job() {
        let mut pending = std::collections::VecDeque::new();
        pending.push_back(AchJob::Set {
            app_id: AppId(440),
            internal_name: "ACH_FIRST".to_string(),
            unlocked: true,
            running: None,
        });
        assert!(update_pending_ach(&mut pending, AppId(440), "ACH_FIRST", false));
        assert_eq!(pending.len(), 1);
        match &pending[0] {
            AchJob::Set { unlocked, .. } => assert!(!unlocked),
            other => panic!("unexpected job: {other:?}"),
        }

        assert!(!update_pending_ach(&mut pending, AppId(440), "ACH_SECOND", true));
        assert!(!update_pending_ach(&mut pending, AppId(620), "ACH_FIRST", true));
        assert_eq!(pending.len(), 1);
    }

    #[test]
    fn parses_schema_defs() {
        let defs = parse_schema(&synthetic_schema());
        assert_eq!(defs.len(), 2);
        assert_eq!(defs[0].stat_id, 4);
        assert_eq!(defs[0].bit, 0);
        assert_eq!(defs[0].internal_name, "ACH_FIRST");
        assert_eq!(defs[0].display_name.as_deref(), Some("First!"));
        assert_eq!(defs[0].description.as_deref(), Some("Do ACH_FIRST"));
        assert_eq!(defs[1].bit, 1);
    }

    #[test]
    fn joins_schema_with_unlocks() {
        let app_id = AppId(440);
        let schema = CPlayerGetGameAchievementsResponse {
            achievements: vec![
                game_ach::Achievement {
                    internal_name: Some("ACH_FIRST".into()),
                    localized_name: Some("First!".into()),
                    localized_desc: Some("Do the first thing.".into()),
                    icon: Some("abc.jpg".into()),
                    icon_gray: Some("abc_gray.jpg".into()),
                    hidden: Some(false),
                    player_percent_unlocked: Some("42.5".into()),
                    internal_key: Some(10),
                    groupid: Some(0),
                    archived: Some(false),
                    ..Default::default()
                },
                game_ach::Achievement {
                    internal_name: Some("ACH_SECRET".into()),
                    localized_name: Some("The secret".into()),
                    localized_desc: Some("Spoiler".into()),
                    hidden: Some(true),
                    internal_key: Some(11),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let user = CPlayerGetUserAchievementsResponse {
            achievements: vec![user_ach::Achievement {
                internal_key: Some(10),
                unlocked: Some(true),
                unlock_time: Some(1_700_000_000),
                ..Default::default()
            }],
            ..Default::default()
        };
        let list = build_achievements(app_id, &schema, &user);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].name, "First!");
        assert!(list[0].unlocked);
        assert_eq!(list[0].unlock_time, 1_700_000_000);
        assert_eq!(list[0].global_percent, Some(42.5));
        assert!(list[0]
            .icon_url
            .as_deref()
            .unwrap_or("")
            .ends_with("/steamcommunity/public/images/apps/440/abc.jpg"));
        assert_eq!(list[1].name, "Hidden achievement");
        assert_eq!(list[1].description, "Unlock this achievement to see what it is.");
        assert!(!list[1].unlocked);
    }

    #[test]
    fn flips_one_bit_and_keeps_the_rest() {
        assert_eq!(next_stat_value(0b0001, 1, true), 0b0011);
        assert_eq!(next_stat_value(0b0011, 0, false), 0b0010);
        let stats = LegacyStats {
            response: CMsgClientGetUserStatsResponse::default(),
            crc_stats: 0,
            blocks: vec![AchievementBlocks {
        achievement_id: Some(4),
                unlock_time: vec![1_700_000_000, 0],
            }],
        };
        assert_eq!(current_bits(&stats, 4), 0b01);
        let stats = LegacyStats {
            response: CMsgClientGetUserStatsResponse {
                stats: vec![steam_protos::c_msg_client_get_user_stats_response::Stats {
                    stat_id: Some(4),
                    stat_value: Some(0b101),
                }],
                ..Default::default()
            },
            crc_stats: 0,
            blocks: Vec::new(),
        };
        assert_eq!(current_bits(&stats, 4), 0b101);
    }
}
