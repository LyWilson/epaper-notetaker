import json
from pathlib import Path

import pytest

MANIFEST = json.loads((Path(__file__).resolve().parents[1] / "site/manifest.json").read_text(encoding="utf-8"))
SETTINGS = slice(0x9000, 0x10000)


def firmware():
    f = bytearray(b"\xff" * 0x12345)
    f[:0x5000], f[0x8000:0x8C00], f[0x10000:] = b"B" * 0x5000, b"T" * 0xC00, b"A" * 0x2345
    return f


def test_the_page_asks_before_erasing():
    # Without this, ESP Web Tools erases the whole chip, because the recorder does not speak Improv.
    assert MANIFEST["new_install_prompt_erase"] is True


def test_an_update_replaces_the_software_and_keeps_the_pairing():
    from site_firmware import cut

    new, chip = firmware(), bytearray(b"o" * 0x20000)
    for offset, data in cut(bytes(new)).values():
        end = offset + -(-len(data) // 0x1000) * 0x1000  # flash is erased in blocks of 4 KB
        chip[offset:end] = b"\xff" * (end - offset)
        chip[offset : offset + len(data)] = data
    assert chip[SETTINGS] == b"o" * 0x7000
    assert chip[: SETTINGS.start] == new[: SETTINGS.start]
    assert chip[SETTINGS.stop : len(new)] == new[SETTINGS.stop :]


@pytest.mark.parametrize("change", [lambda f: f.__setitem__(0x9000, 1), lambda f: f.__delitem__(slice(0x10000, None))])
def test_firmware_that_does_not_fit_the_manifest_is_refused(change):
    from site_firmware import cut

    f = firmware()
    change(f)
    with pytest.raises(SystemExit):
        cut(bytes(f))
