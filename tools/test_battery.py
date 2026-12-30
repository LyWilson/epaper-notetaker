from battery import curve, read, report, runs

HEADER = "time,up_s,state,mv\n"


def log(state, minutes, first, last, start=0):
    step = (last - first) / minutes
    return "".join(f"2026-12-29 14:02:00,{start + i * 60},{state},{round(first + step * i)}\n" for i in range(minutes + 1))


def test_a_full_recording_gives_hours_and_a_curve():
    # Switched on idle, recorded until empty, then started again by the cable.
    text = HEADER + log("idle", 2, 4100, 4100) + log("rec", 200, 4060, 3260, 180) + log("usb", 30, 3700, 4100)
    [(state, points, empty)] = runs(read(text))
    assert (state, empty) == ("rec", True)
    assert "recording: 3 h 20 min, 4060 to 3260 mV, until it switched off" in report(text)
    c = curve(points)
    assert [p for _, p in c] == [100, 85, 70, 55, 40, 25, 12, 3, 0]
    assert abs(c[3][0] - 3700) <= 10 and [mv for mv, _ in c] == sorted((mv for mv, _ in c), reverse=True)


def test_plugging_in_early_is_not_an_empty_battery():
    text = HEADER + log("idle", 60, 4060, 3900) + log("usb", 5, 3950, 4000, 3660)
    assert "idle: 1 h 00 min" in report(text) and "stopped before" in report(text) and "curve" not in report(text)


def test_time_on_a_wall_charger_does_not_count():
    text = HEADER + log("idle", 90, 3300, 4100) + log("idle", 300, 4060, 3260, 5460)
    assert "idle: 5 h 0" in report(text) and "until it switched off" in report(text)


def test_two_runs_after_each_other_stay_apart():
    text = HEADER + log("rec", 100, 4060, 3300) + log("rec", 50, 4060, 3600)
    assert [len(p) for _, p, _ in runs(read(text))] == [101, 51]


def test_lines_without_a_clock_or_cut_short_are_handled():
    assert read(HEADER + ",60,idle,4051\n2026-12-29 14:0\x00\xff\n2026-12-29 14:02:00,120,rec\n") == [(60, "idle", 4051)]
    assert "Nothing measured" in report(HEADER)


def test_a_wall_charger_after_the_run_does_not_count_either():
    for full in (4060, 4000):
        text = HEADER + log("idle", 300, full, 3300) + log("idle", 90, 3310, 4100, 18060) + log("usb", 5, 4100, 4100, 23520)
        [(_, points, empty)] = runs(read(text))
        assert (len(points), points[0][1], points[-1][1], empty) == (301, full, 3300, False)


def test_a_slow_run_after_charging_starts_where_the_charger_was_removed():
    text = HEADER + log("idle", 60, 3300, 4100) + log("idle", 120, 4100, 4095, 3660) + log("idle", 1000, 4060, 3260, 10920)
    [(_, points, empty)] = runs(read(text))
    assert 1000 <= len(points) <= 1003 and empty


def test_a_number_cut_short_is_not_a_voltage():
    text = HEADER + log("rec", 200, 4060, 3260) + "2026-12-29 17:26:00,12060,rec,3"
    assert "recording: 3 h 20 min, 4060 to 3260 mV" in report(text)


def test_reading_right_after_plugging_in_is_not_an_empty_battery():
    assert "stopped before" in report(HEADER + log("idle", 60, 4060, 3900))


def test_a_short_start_before_the_run_stays_apart():
    on = "2026-12-29 14:00:00,2,on,4060\n"
    text = HEADER + on + log("idle", 1, 4060, 4060, 15) + on + log("idle", 120, 3600, 3260, 90)
    assert "idle: 2 h 00 min, 3600 to 3260 mV" in report(text) and "curve" not in report(text)


def test_a_wavering_voltage_is_one_run():
    wave = "".join(f",{i * 60},rec,{4050 - i * 3 + (25 if i % 7 == 0 else 0)}\n" for i in range(250))
    [(_, points, empty)] = runs(read(HEADER + wave))
    assert len(points) == 250 and empty


def test_one_odd_reading_does_not_split_a_run():
    for odd in (90, -300):
        rows = "".join(f",{i * 60},rec,{4050 - i * 3 + (odd if i == 100 else 0)}\n" for i in range(250))
        [(_, points, empty)] = runs(read(HEADER + rows))
        assert len(points) == 250 and empty
