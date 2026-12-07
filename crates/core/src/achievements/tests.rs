use super::*;
use std::path::Path;
use std::sync::Mutex;

const PLAYER: &str = r#"{"playerstats":{"steamID":"76561198000000001","gameName":"Portal 2","achievements":[
    {"apiname":"ACH.SURVIVE_CONTAINER_RIDE","achieved":1,"unlocktime":1700000000,"name":"Wake Up Call","description":"Survive the manual override"},
    {"apiname":"ACH.WAKE_UP","achieved":1,"unlocktime":1700500000,"name":"You Monster","description":"Reunite with GLaDOS"},
    {"apiname":"ACH.LASER","achieved":0,"unlocktime":0,"name":"Undiscouraged","description":"Complete the first test"},
    {"apiname":"ACH.SECRET","achieved":0,"unlocktime":0,"name":"Secret","description":""},
    {"apiname":"ACH.RARE","achieved":0,"unlocktime":0,"name":"","description":"Hard"},
    {"apiname":7,"achieved":1}],"success":true}}"#;

const SCHEMA: &str = r#"{"game":{"availableGameStats":{"achievements":[
    {"name":"ACH.SECRET","displayName":"Secret","hidden":1},{"name":"ACH.LASER","hidden":0}]}}}"#;

const GLOBAL: &str = r#"{"achievementpercentages":{"achievements":[
    {"name":"ACH.LASER","percent":"88.5"},{"name":"ACH.RARE","percent":2.5},{"name":"ACH.WAKE_UP","percent":"lots"},
    {"name":"ACH.SECRET","percent":140}]}}"#;

#[test]
fn steams_three_answers_are_read_together() {
    let list = read_steam(PLAYER, Some(SCHEMA), Some(GLOBAL)).unwrap().unwrap();
    let names: Vec<&str> = list.iter().map(|one| one.name.as_str()).collect();
    // Earned first, latest first; then the rest, the most commonly earned first.
    // A row Steam words oddly is passed over; one with no name goes by its own.
    assert_eq!(names, ["You Monster", "Wake Up Call", "Undiscouraged", "ACH.RARE", "Secret"]);
    assert_eq!(list[0].earned, Some(1_700_500_000));
    assert_eq!(list[2].earned, None);
    assert_eq!(list[2].percent, Some(88.5));
    assert_eq!(list[3].percent, Some(2.5));
    assert_eq!(list[0].percent, None, "a share that is not a number is no share");
    assert_eq!(list[4].percent, None, "nor one over a hundred");
    assert!(list[4].hidden && !list[2].hidden);
    assert_eq!(list[1].about, "Survive the manual override");

    // Without the other two answers: still the list, unranked; and with no word of
    // which are hidden, none not yet earned is taken to be shown.
    let bare = read_steam(PLAYER, None, None).unwrap().unwrap();
    assert_eq!(bare.len(), 5);
    assert!(bare.iter().all(|one| one.percent.is_none() && one.hidden == one.earned.is_none()));
    assert!(read_steam(PLAYER, Some("<html>"), None).unwrap().unwrap()[2].hidden);

    // A game with none, and an answer that is not Steam's.
    assert_eq!(read_steam(r#"{"playerstats":{"success":true}}"#, None, None), Some(None));
    assert_eq!(
        read_steam(r#"{"playerstats":{"error":"Requested app has no stats","success":false}}"#, None, None),
        Some(None)
    );
    assert_eq!(read_steam("<html>", None, None), None);
}

#[derive(Default)]
struct Steam {
    asked: Mutex<Vec<String>>,
}

impl Http for Steam {
    fn get(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        if url.starts_with(STEAM_GLOBAL_URL) {
            return Ok(GLOBAL.to_string());
        }
        Err(Error::NotFound(url.to_string()))
    }
    fn get_private(&self, url: &str) -> Result<String> {
        self.asked.lock().unwrap().push(url.to_string());
        if url.starts_with(STEAM_PLAYER_URL) && url.contains("appid=620&") {
            return Ok(PLAYER.to_string());
        }
        if url.starts_with(STEAM_PLAYER_URL) && url.contains("appid=10&") {
            return Err(Error::Status { code: 400, url: url.to_string() });
        }
        if url.starts_with(STEAM_SCHEMA_URL) {
            return Ok(SCHEMA.to_string());
        }
        Err(Error::Status { code: 403, url: url.to_string() })
    }
    fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
        Err(Error::NotFound(url.to_string()))
    }
}

#[test]
fn steam_is_asked_with_the_key_and_never_repeats_it() {
    let key = "0123456789ABCDEF0123456789ABCDEF";
    let store = Steam::default();
    let list = steam_achievements(&store, key).unwrap();
    assert_eq!(list.len(), 5);
    let asked = store.asked.lock().unwrap().clone();
    assert!(asked[0].starts_with(STEAM_PLAYER_URL) && asked[0].contains("l=german"));
    // The share of players is asked without the key: anyone may ask it.
    assert!(asked.iter().any(|url| url.starts_with(STEAM_GLOBAL_URL) && !url.contains(key)));

    // A game with none: nothing, and no error.
    assert_eq!(steam(&store, key, "76561198000000001", 10, "german").unwrap(), None);
    // Steam refusing the key: said without the address, which holds it.
    let refused = steam(&store, key, "76561198000000001", 99, "german").unwrap_err().to_string();
    assert!(refused.contains("403") && !refused.contains(key), "{refused}");
    // Nothing odd is put into an address.
    assert!(steam(&store, "key&x=1", "76561198000000001", 620, "german").is_err());
    assert!(steam(&store, key, "7656/../", 620, "german").is_err());
}

fn steam_achievements(http: &dyn Http, key: &str) -> Result<Vec<Achievement>> {
    Ok(steam(http, key, "76561198000000001", 620, "german")?.unwrap_or_default())
}

#[test]
fn gogs_answer_is_read_as_galaxy_reads_it() {
    let answer = r#"{"total_count":4,"limit":1000,"page_token":"","items":[
        {"achievement_id":"1","achievement_key":"first","visible":true,"name":"First Blood","description":"Win a fight",
         "image_url_unlocked":"https://images.gog.com/a.png","date_unlocked":"2024-03-02T10:00:00+0000","rarity":45.5,
         "rarity_level_description":"Common","rarity_level_slug":"common"},
        {"achievement_key":"secret","visible":false,"name":"Secret","description":"Spoiler","date_unlocked":null,"rarity":1.5},
        {"achievement_key":"open","visible":true,"name":"","description":"Reach the end","date_unlocked":null,"rarity":130},
        {"achievement_key":"odd","visible":null,"name":"Odd","description":null,"date_unlocked":null,"rarity":null},
        {"achievement_key":7}],"achievements_mode":"all_visible"}"#;
    let list = read_gog(answer).unwrap().unwrap();
    let names: Vec<&str> = list.iter().map(|one| one.name.as_str()).collect();
    // Earned first; then the most commonly earned; a field GOG leaves empty (`null`)
    // loses nothing else; a row GOG words oddly is passed over.
    assert_eq!(names, ["First Blood", "Secret", "open", "Odd"]);
    assert!(!list[3].hidden && list[3].about.is_empty());
    assert_eq!(list[0].earned, Some(1_709_337_600), "to the day");
    assert_eq!(list[0].percent, Some(45.5));
    assert!(list[1].hidden && list[1].earned.is_none() && !list[0].hidden);
    assert_eq!(list[2].percent, None, "no share over a hundred");
    assert_eq!(read_gog(r#"{"items":[]}"#), Some(None));
    assert_eq!(read_gog("<html>"), None);
}

#[test]
fn gog_is_asked_with_the_games_key_and_plain_words_only() {
    #[derive(Default)]
    struct Gog {
        asked: Mutex<Vec<(String, String)>>,
    }
    impl Http for Gog {
        fn get(&self, url: &str) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
        fn get_signed(&self, url: &str, authorization: &str) -> Result<String> {
            self.asked.lock().unwrap().push((url.to_string(), authorization.to_string()));
            if url.contains("/users/9/") {
                return Err(Error::Status { code: 404, url: url.to_string() });
            }
            Ok(r#"{"items":[{"achievement_key":"a","name":"A","visible":true,"date_unlocked":null}]}"#.to_string())
        }
        fn download(&self, url: &str, _: &Path, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<String> {
            Err(Error::NotFound(url.to_string()))
        }
    }
    let store = Gog::default();
    assert_eq!(gog(&store, "GAMEKEY", "51234567890123456", "48628349957132247", "en-US").unwrap().unwrap().len(), 1);
    let asked = store.asked.lock().unwrap()[0].clone();
    assert_eq!(
        asked,
        (
            "https://gameplay.gog.com/clients/51234567890123456/users/48628349957132247/achievements?locale=en-US"
                .into(),
            "Bearer GAMEKEY".into()
        )
    );
    assert_eq!(gog(&store, "GAMEKEY", "51234567890123456", "9", "en-US").unwrap(), None);
    assert!(gog(&store, "GAMEKEY", "5123/../x", "48628349957132247", "en-US").is_err());
    assert!(gog(&store, "GAMEKEY", "51234567890123456", "4862?x=1", "en-US").is_err());
}
