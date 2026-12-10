"""QA C480–C482: a test copy (BAKIN_HOME) never defaults to the user's own folders."""

from pathlib import Path

from bakin import mediadl, paths, service


def test_downloads_and_home_are_inside_bakin_home(tmp_path, monkeypatch):
    h = tmp_path / "copia"
    monkeypatch.setenv("BAKIN_HOME", str(h))
    assert paths.user_downloads_dir() == h / "Descargas"
    assert paths.user_home() == h
    assert paths.expand_user("~") == h
    assert paths.expand_user("~/Música") == h / "Música"
    assert paths.expand_user("~\\Videos\\x") == h / "Videos" / "x"
    assert paths.expand_user(Path("~") / "y") == h / "y"
    assert paths.expand_user(str(tmp_path / "abs")) == tmp_path / "abs"
    assert paths.user_file_dirs()[0] == h / "Descargas"


def test_without_a_test_copy_it_is_the_users_folder(monkeypatch):
    monkeypatch.delenv("BAKIN_HOME")
    assert paths.test_home() is None
    assert paths.expand_user("~/x") == Path("~/x").expanduser()
    assert paths.user_downloads_dir().is_absolute()


def test_out_dir_default_is_worked_out_on_each_load(tmp_path, monkeypatch):
    # not at import: a BAKIN_HOME set after `import service` still wins
    assert service.DEFAULT_SETTINGS["out_dir"] == ""
    for name in ("a", "b"):
        monkeypatch.setenv("BAKIN_HOME", str(tmp_path / name))
        assert service.load_settings()["out_dir"] == str(tmp_path / name / "Descargas")
        assert service._library_root(None) == (tmp_path / name / "Descargas").resolve()
    service.save_settings(dict(service.load_settings(), out_dir="~/Bajadas"))
    assert service._library_root(None) == (tmp_path / "b" / "Bajadas").resolve()


def test_a_preset_folder_with_a_tilde_stays_in_the_copy(tmp_path, monkeypatch):
    h = tmp_path / "copia"
    monkeypatch.setenv("BAKIN_HOME", str(h))
    root = paths.user_downloads_dir()
    assert mediadl.destination({"folder": "Música"}, root) == h / "Descargas" / "Música"
    assert mediadl.destination({"folder": "~/Música"}, root) == h / "Música"
    # its Descargas is inside its data folder (BAKIN_HOME) and still a valid download folder
    assert mediadl.check_folder({"folder": "Música"}, root) is None
    assert mediadl.check_folder({"folder": str(h / "logs")}, root) is not None
    assert paths.is_private(h / "logs", paths.app_dir())
    assert not paths.is_private(h / "Descargas" / "x", paths.app_dir())
