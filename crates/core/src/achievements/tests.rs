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
