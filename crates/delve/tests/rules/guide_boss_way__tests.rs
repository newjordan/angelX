//! The way to the boss: five minutes on a floor with its guardian still
//! unfound, and an arrow points the way.
use super::*;

fn guarded() -> Run {
    (1..200)
        .map(|seed| {
            let mut run = Run::new(seed, 1, None);
            run.enemies.clear();
            run
        })
        .find(|run| run.guardian_icon_room().is_some_and(|g| g != run.at))
        .expect("some first floor keeps a guardian")
}

fn late(mut run: Run) -> Run {
    run.floor_began = 1;
    run.tick = 1 + BOSS_HINT_AFTER;
    run
}

#[test]
fn no_arrow_until_five_minutes_on_the_floor() {
    let mut run = guarded();
    run.floor_began = 100;
    run.tick = 100 + BOSS_HINT_AFTER - 1;
    assert!(run.boss_way(Some(1)).is_none(), "not yet");
    run.tick += 1;
    assert!(run.boss_way(Some(1)).is_some(), "five minutes: the way to the boss");
    assert_eq!(BOSS_HINT_AFTER, 5 * 60 * u64::from(HZ));
}

#[test]
fn the_arrow_leads_room_by_room_to_the_guardian() {
    let mut run = late(guarded());
    run.works.key.hold = keyring::Hold::Carried { knight: 1, x: 0.0, y: 0.0 };
    let aim = run.guardian_icon_room().unwrap();
    let mut steps = 0;
    while let Some(((x, y), name)) = run.boss_way(Some(1)) {
        assert_eq!(name, TO_THE_BOSS);
        let room = run.room();
        let (w, h) = (room.width(), room.height());
        let dir = if y < h * 0.25 {
            0
        } else if x > w * 0.75 {
            1
        } else if y > h * 0.75 {
            2
        } else {
            3
        };
        run.at = run.dungeon.neighbour(run.at, dir).expect("a doorway");
        run.enemies.clear();
        steps += 1;
        assert!(steps < 40, "the arrow arrives, never circling");
    }
    assert_eq!(run.at, aim, "it ends in the guardian's hall");
}

#[test]
fn a_guardian_found_or_fallen_is_pointed_at_no_more() {
    let mut run = late(guarded());
    assert!(run.boss_way(Some(1)).is_some());
    let aim = run.guardian_icon_room().unwrap();
    run.dungeon.rooms[aim].visited = true;
    assert!(run.boss_way(Some(1)).is_none(), "found: the map marks it now");
    run.dungeon.rooms[aim].visited = false;
    match run.boss_gates.as_mut() {
        Some(g) => g.guardian_defeated = true,
        None => run.dungeon.rooms[aim].cleared = true,
    }
    assert!(run.boss_way(Some(1)).is_none(), "fallen");
    let home = Run::at_home(41, 1, None, Default::default(), Default::default());
    assert!(home.boss_way(Some(1)).is_none(), "nothing at home");
}

#[test]
fn an_old_saves_floor_starts_its_clock_at_the_next_tick() {
    let mut run = guarded();
    run.floor_began = 0;
    run.tick = 10 * BOSS_HINT_AFTER;
    assert!(run.boss_way(Some(1)).is_none(), "no clock, no arrow");
    run.keep_floor_clock();
    assert_eq!(run.floor_began, run.tick);
    assert!(run.boss_way(Some(1)).is_none(), "five minutes from now");
    let mut run = Run::new(41, 1, None);
    run.tick = 5000;
    run.enemies.clear();
    run.descend();
    if run.dungeon.depth == 2 {
        assert_eq!(run.floor_began, 5000);
    }
}

#[test]
fn the_floors_clock_saves_and_is_captured_and_every_seat_reads_it() {
    let run = late(guarded());
    let text = serde_json::to_string(&run).expect("the run saves");
    let back: Run = serde_json::from_str(&text).expect("and reads back");
    assert_eq!(back.floor_began, run.floor_began);
    assert_eq!(back.boss_way(Some(1)), run.boss_way(Some(1)), "the arrow is the same from the save");
    let captured = runtime_state::capture(&run).expect("the rules' capture takes it");
    assert_eq!(captured.run["floor_began"], 1);
    let tree = crate::wire::publish(&run).expect("the tick's tree");
    let seat = crate::wire::seat_tree(&tree, Some(0));
    let seen = crate::wire::read(&seat).expect("a seat reads it");
    assert_eq!(seen.floor_began, run.floor_began);
    assert_eq!(seen.boss_way(Some(1)), run.boss_way(Some(1)));
}

#[test]
fn on_an_open_map_it_points_along_the_passages_to_the_guardian() {
    let mut run = Run::new(41, 1, None);
    run.open_floor_for_test(3);
    run.enemies.clear();
    let mut run = late(run);
    let open = run.dungeon.open.clone().unwrap();
    let g = usize::from(open.guardian);
    let mut steps = 0;
    loop {
        let ((x, y), name) = run.boss_way(Some(1)).expect("the guardian unfound is pointed at");
        assert_eq!(name, TO_THE_BOSS);
        let to = open.nearest(x, y);
        let here = {
            let h = &run.players[&1];
            open.nearest(h.x, h.y)
        };
        assert!(
            to == g || open.links.iter().any(|&(a, b)| (usize::from(a), usize::from(b)) == (here, to) || (usize::from(b), usize::from(a)) == (here, to)),
            "the next chamber along the passages"
        );
        if to == g {
            break;
        }
        let hero = run.players.get_mut(&1).unwrap();
        (hero.x, hero.y) = (x, y);
        steps += 1;
        assert!(steps < 30, "it arrives");
    }
    run.dungeon.open.as_mut().unwrap().chambers[g].seen = true;
    assert!(run.boss_way(Some(1)).is_none(), "stood in, it is found");
}

#[test]
fn a_shut_boss_door_with_nobody_holding_its_key_leads_to_the_key_first() {
    let mut run = (1..200)
        .map(|seed| {
            let mut run = Run::new(seed, 1, None);
            run.enemies.clear();
            late(run)
        })
        .find(|run| run.boss_gates.is_some() && run.boss_way(Some(1)).is_some())
        .expect("a first floor with a Boss Key");
    run.works.key.door = keyring::Door::Locked;
    let aim = run.guardian_icon_room().unwrap();
    let mut far = vec![usize::MAX; run.dungeon.rooms.len()];
    let mut queue = std::collections::VecDeque::from([run.at]);
    far[run.at] = 0;
    while let Some(r) = queue.pop_front() {
        for dir in 0..4 {
            if let Some(next) = run.dungeon.neighbour(r, dir)
                && far[next] == usize::MAX
                && next != aim
            {
                far[next] = far[r] + 1;
                queue.push_back(next);
            }
        }
    }
    let room = (0..far.len())
        .filter(|&r| far[r] != usize::MAX && r != run.at)
        .max_by_key(|&r| (far[r], r))
        .expect("a room to hide the key in");
    run.works.key.hold = keyring::Hold::Lying { room, x: 10.0, y: 10.0 };
    let start = run.at;
    let mut steps = 0;
    while let Some(((x, y), name)) = run.boss_way(Some(1)) {
        assert_eq!(name, TO_THE_KEY);
        let r = run.room();
        let (w, h) = (r.width(), r.height());
        let dir = if y < h * 0.25 { 0 } else if x > w * 0.75 { 1 } else if y > h * 0.75 { 2 } else { 3 };
        run.at = run.dungeon.neighbour(run.at, dir).expect("a doorway");
        steps += 1;
        assert!(steps < 40, "it arrives");
    }
    assert_eq!(run.at, room, "it ends where the key lies");
    run.works.key.hold = keyring::Hold::Carried { knight: 1, x: 10.0, y: 10.0 };
    run.at = start;
    assert_eq!(run.boss_way(Some(1)).map(|w| w.1), Some(TO_THE_BOSS));
}
