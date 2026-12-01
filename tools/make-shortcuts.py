"""Generate SyncTa's Apple Shortcuts as unsigned .shortcut files (XML property lists).

    python tools/make-shortcuts.py          -> shortcuts/unsigned/*.shortcut

iOS only imports *signed* shortcuts. Signing needs a Mac, but only when this file changes:
shortcuts/release.sh signs the files and commits them to shortcuts/signed/, and every GitHub release
attaches those automatically. The structure follows the plist format used by the
Shortcuts app (as encoded by the open-source Cherri compiler): actions reference each other's
output by UUID, and text with variables is a WFTextTokenString whose U+FFFC placeholders are
mapped in attachmentsByRange by UTF-16 offset.

All four shortcuts read their connection settings from iCloud Drive/Shortcuts/SyncTa/config.json,
which "SyncTa Pair" writes from the pairing QR code on Windows (see src/setup.rs: pairing_payload).
"""
import plistlib
import uuid
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "shortcuts" / "unsigned"
CONFIG_PATH = "SyncTa/config.json"
OBJ = "￼"  # placeholder character for an inline variable

CLIENT_VERSION = "5114.0.8.3"  # Shortcuts on iOS/macOS 27.2
# Shortcuts icons can only use Apple's glyphs and colour palette (no custom images). Dark grey with a
# white glyph is the closest match to the SyncTa app tile. Values from the Cherri compiler's tables
# (RGBA): "darkgray" = 255, "gray" = 3031607807.
ICON_COLOR = 255
GLYPHS = {"paperAirplane": 59836, "clipboard": 59711, "downloadArrow": 59693, "QRCode": 59819}


# Action UUIDs are derived from the shortcut name and a counter, so the same source always produces
# byte-identical files. CI uses that to check that the committed unsigned files are current and that
# the signed copies in shortcuts/signed/ were made from them (SOURCE.sha256).
_ids = {"scope": "", "n": 0}


def new_uuid() -> str:
    _ids["n"] += 1
    return str(uuid.uuid5(uuid.NAMESPACE_URL, f"https://github.com/Vapor-ex/SyncTa/{_ids['scope']}/{_ids['n']}")).upper()


class Out:
    """Reference to an earlier action's output."""

    def __init__(self, uid: str, name: str):
        self.uid, self.name = uid, name

    def ref(self, key: str | None = None) -> dict:
        v = {"Type": "ActionOutput", "OutputUUID": self.uid, "OutputName": self.name}
        if key:
            v["Aggrandizements"] = [{"Type": "WFDictionaryValueVariableAggrandizement", "DictionaryKey": key}]
        return v


def variable(name: str, key: str | None = None) -> dict:
    v = {"Type": "Variable", "VariableName": name}
    if key:
        v["Aggrandizements"] = [{"Type": "WFDictionaryValueVariableAggrandizement", "DictionaryKey": key}]
    return v


SHORTCUT_INPUT = {"Type": "ExtensionInput"}


def text(*parts) -> dict:
    """WFTextTokenString from literal strings and variable references."""
    s, attachments = "", {}
    for p in parts:
        if isinstance(p, str):
            s += p
        else:
            pos = len(s.encode("utf-16-le")) // 2
            attachments[f"{{{pos}, 1}}"] = p
            s += OBJ
    return {"WFSerializationType": "WFTextTokenString", "Value": {"string": s, "attachmentsByRange": attachments}}


def token(ref: dict) -> dict:
    return {"WFSerializationType": "WFTextTokenAttachment", "Value": ref}


def fields(items) -> dict:
    """WFDictionaryFieldValue from (key, item_type, value). Item types: 0 text, 5 file."""
    return {
        "WFSerializationType": "WFDictionaryFieldValue",
        "Value": {
            "WFDictionaryFieldValueItems": [
                {"WFItemType": t, "WFKey": text(k), "WFValue": v} for k, t, v in items
            ]
        },
    }


class Shortcut:
    def __init__(self, name: str, glyph: str):
        self.name, self.glyph, self.actions = name, GLYPHS[glyph], []
        _ids["scope"], _ids["n"] = name, 0

    def add(self, ident: str, params: dict, output: str | None = None) -> Out | None:
        uid = new_uuid()
        p = dict(params)
        if output:
            p["UUID"] = uid
            p["CustomOutputName"] = output
        self.actions.append({"WFWorkflowActionIdentifier": f"is.workflow.actions.{ident}", "WFWorkflowActionParameters": p})
        return Out(uid, output) if output else None

    # control flow -------------------------------------------------------------------------
    def if_has_value(self, ref: dict) -> str:
        group = new_uuid()
        self.add("conditional", {
            "GroupingIdentifier": group, "WFControlFlowMode": 0, "WFCondition": 100,  # 100 = "has any value"
            "WFInput": {"Type": "Variable", "Variable": token(ref)},
        })
        return group

    # Note: there is deliberately no "contains" condition helper. A generated condition 99
    # ("contains") imported on iOS 27 with its comparison value missing ("Please choose a value
    # for each parameter"), so checks use Get Dictionary Value + "has any value" instead.

    def value(self, source: dict, key: str, output: str) -> Out:
        """Explicit Get Dictionary Value action (more robust than key aggrandizements on variables)."""
        return self.add("getvalueforkey", {
            "WFInput": token(source), "WFDictionaryKey": text(key), "WFGetDictionaryValueType": "Value",
        }, output)

    def otherwise(self, group: str):
        self.add("conditional", {"GroupingIdentifier": group, "WFControlFlowMode": 1})

    def end_if(self, group: str):
        self.add("conditional", {"GroupingIdentifier": group, "WFControlFlowMode": 2, "UUID": new_uuid()})

    def repeat_each(self, ref: dict) -> str:
        group = new_uuid()
        self.add("repeat.each", {"GroupingIdentifier": group, "WFControlFlowMode": 0, "WFInput": token(ref)})
        return group

    def end_repeat(self, group: str):
        self.add("repeat.each", {"GroupingIdentifier": group, "WFControlFlowMode": 2, "UUID": new_uuid()})

    # building blocks ----------------------------------------------------------------------
    def connection(self):
        """Read config.json and build the API base URL and Authorization header value."""
        f = self.add("documentpicker.open", {
            "WFGetFilePath": text(CONFIG_PATH), "WFFileErrorIfNotFound": True, "WFShowFilePicker": False,
        }, "SyncTa Config File")
        cfg = self.add("detect.dictionary", {"WFInput": token(f.ref())}, "SyncTa Config")
        host = self.value(cfg.ref(), "host", "Windows Host")
        port = self.value(cfg.ref(), "port", "Windows Port")
        tok = self.value(cfg.ref(), "token", "Windows Token")
        name = self.value(cfg.ref(), "name", "Windows Name")
        base = self.add("gettext", {
            "WFTextActionText": text("https://", host.ref(), ":", port.ref(), "/api/v1"),
        }, "SyncTa API")
        auth = self.add("gettext", {"WFTextActionText": text("Bearer ", tok.ref())}, "SyncTa Auth")
        return name, base, auth

    def request(self, base: Out, auth: Out, path: tuple, method: str = "GET", body: dict | None = None,
                output: str = "Contents of URL") -> Out:
        params = {
            "WFURL": text(base.ref(), *path),
            "WFHTTPMethod": method,
            "ShowHeaders": True,
            "WFHTTPHeaders": fields([("Authorization", 0, text(auth.ref()))]),
        }
        params.update(body or {})
        return self.add("downloadurl", params, output)

    def notify(self, *body):
        self.add("notification", {"WFNotificationActionBody": text(*body), "WFNotificationActionSound": False})

    def plist(self, types: list, inputs: list | None = None, uses_input: bool = False,
              quick_action_surfaces: list | None = None) -> dict:
        """types: where the shortcut appears. "ActionExtension" = share sheet, "MenuBar" = the Shortcuts
        menu in the Mac menu bar, "QuickActions" = Mac Quick Action (surfaces "Finder", "Services")."""
        return {
            "WFQuickActionSurfaces": quick_action_surfaces or [],
            "WFWorkflowActions": self.actions,
            "WFWorkflowClientVersion": CLIENT_VERSION,
            "WFWorkflowMinimumClientVersion": 900,
            "WFWorkflowMinimumClientVersionString": "900",
            "WFWorkflowIcon": {"WFWorkflowIconStartColor": ICON_COLOR, "WFWorkflowIconGlyphNumber": self.glyph},
            "WFWorkflowImportQuestions": [],
            "WFWorkflowTypes": types,
            "WFWorkflowInputContentItemClasses": inputs or [],
            "WFWorkflowOutputContentItemClasses": [],
            "WFWorkflowHasShortcutInputVariables": uses_input,
            "WFWorkflowNoInputBehavior": {},
        }


def syncta_pair() -> tuple[Shortcut, dict]:
    sc = Shortcut("SyncTa Pair", "QRCode")
    code = sc.add("scanbarcode", {}, "QR Code")
    # On iPhone the scan result also carries an image of the code, and "Get Dictionary from Input"
    # parses that image's metadata ({Exif}, PixelWidth, ...) instead of the JSON. Take the text first.
    qr_text = sc.add("gettext", {"WFTextActionText": text(code.ref())}, "QR Text")
    # Recognise a SyncTa code by its "syncta" key. "Has any value" (condition 100) needs no extra
    # parameter; a "contains" condition left Shortcuts asking to "choose a value for each parameter".
    data = sc.add("detect.dictionary", {"WFInput": token(qr_text.ref())}, "Pairing Data")
    marker = sc.value(data.ref(), "syncta", "SyncTa Marker")
    g = sc.if_has_value(marker.ref())
    # Save File names a text item by its type (".txt"), ignoring the ".json" in the path, so the
    # other shortcuts couldn't find config.json. Name it explicitly, without an added extension.
    named = sc.add("setitemname", {
        "WFInput": token(qr_text.ref()), "WFName": text(CONFIG_PATH.rsplit("/", 1)[-1]),
        "WFDontIncludeFileExtension": True,
    }, "Config File")
    sc.add("documentpicker.save", {
        "WFInput": token(named.ref()), "WFFileDestinationPath": text(CONFIG_PATH),
        "WFSaveFileOverwrite": True, "WFAskWhereToSave": False,
    })
    host = sc.value(data.ref(), "host", "Windows Host")
    setup = sc.value(data.ref(), "setup", "Setup Port")
    name = sc.value(data.ref(), "name", "Windows Name")
    url = sc.add("gettext", {"WFTextActionText": text("http://", host.ref(), ":", setup.ref(), "/ca.cer")}, "Certificate URL")
    sc.add("openurl", {"WFInput": token(url.ref()), "Show-WFInput": True})
    sc.add("alert", {
        "WFAlertActionTitle": text("Paired with ", name.ref()),
        "WFAlertActionMessage": text(
            "Now trust the certificate that just downloaded:\n"
            "1. Settings → General → VPN & Device Management → SyncTa Local CA → Install\n"
            "2. Settings → General → About → Certificate Trust Settings → turn on SyncTa Local CA\n\n"
            "On a Mac: open the downloaded file and set it to Always Trust in Keychain Access."
        ),
        "WFAlertActionCancelButtonShown": False,
    })
    sc.otherwise(g)
    sc.add("alert", {
        "WFAlertActionTitle": text("Not a SyncTa code"),
        "WFAlertActionMessage": text("Run `SyncTa pair` on Windows and scan the QR code it shows."),
        "WFAlertActionCancelButtonShown": False,
    })
    sc.end_if(g)
    return sc, sc.plist(["WFWorkflowTypeShowInSearch"])


def send_to_pc() -> tuple[Shortcut, dict]:
    sc = Shortcut("DropTa", "paperAirplane")
    pc_name, base, auth = sc.connection()
    loop = sc.repeat_each(SHORTCUT_INPUT)
    # A file-typed *Form* field arrived on Windows without the file part (0-byte upload), so send
    # the item itself as the request body and pass its original name in the URL. Windows adds an
    # extension from the content if the name has none (e.g. IMG_1234 -> IMG_1234.heic).
    base_name = sc.add("properties.files", {
        "WFInput": token(variable("Repeat Item")), "WFContentItemPropertyName": "Name",
    }, "Item Name")
    extension = sc.add("properties.files", {
        "WFInput": token(variable("Repeat Item")), "WFContentItemPropertyName": "File Extension",
    }, "Item Extension")
    full_name = sc.add("gettext", {"WFTextActionText": text(base_name.ref(), ".", extension.ref())}, "Upload Name")
    encoded = sc.add("urlencode", {"WFInput": text(full_name.ref()), "WFEncodeMode": "Encode"}, "Encoded Upload Name")
    sc.request(base, auth, ("/files?name=", encoded.ref()), "POST", {
        "WFHTTPBodyType": "File",
        "WFRequestVariable": token(variable("Repeat Item")),
    })
    sc.end_repeat(loop)
    sc.notify("Sent to ", pc_name.ref())
    inputs = ["WFGenericFileContentItem", "WFImageContentItem", "WFPDFContentItem", "WFAVAssetContentItem",
              "WFStringContentItem", "WFURLContentItem", "WFRichTextContentItem"]
    # Mac: right-click files in Finder → Quick Actions → DropTa (and the Services menu).
    return sc, sc.plist(["ActionExtension", "QuickActions", "WFWorkflowTypeShowInSearch"], inputs,
                        uses_input=True, quick_action_surfaces=["Finder", "Services"])


def send_clipboard() -> tuple[Shortcut, dict]:
    sc = Shortcut("CopyTa", "clipboard")
    pc_name, base, auth = sc.connection()
    clip = sc.add("getclipboard", {}, "Clipboard")
    g = sc.if_has_value(clip.ref())
    sc.request(base, auth, ("/clipboard",), "POST", {
        "WFHTTPBodyType": "JSON",
        "WFJSONValues": fields([("text", 0, text(clip.ref()))]),
    })
    sc.notify("Clipboard sent to ", pc_name.ref())
    sc.end_if(g)
    return sc, sc.plist(["MenuBar", "WFWorkflowTypeShowInSearch"])  # Mac: in the menu bar


def get_from_pc() -> tuple[Shortcut, dict]:
    sc = Shortcut("GetTa", "downloadArrow")
    pc_name, base, auth = sc.connection()
    clip = sc.request(base, auth, ("/clipboard",), output="Windows Clipboard")
    g = sc.if_has_value(clip.ref())
    sc.add("setclipboard", {"WFInput": token(clip.ref())})
    sc.end_if(g)
    queue = sc.request(base, auth, ("/queue",), output="Queue")
    loop = sc.repeat_each(queue.ref())
    file_name = sc.value(variable("Repeat Item"), "name", "File Name")
    is_media = sc.value(variable("Repeat Item"), "media", "Is Media")
    encoded = sc.add("urlencode", {"WFInput": text(file_name.ref()), "WFEncodeMode": "Encode"}, "Encoded Name")
    item = sc.request(base, auth, ("/queue/", encoded.ref()), output="Queued File")
    # Save File would otherwise name the item after its type (see SyncTa Pair), so set the
    # original name explicitly; it already carries its extension.
    named = sc.add("setitemname", {
        "WFInput": token(item.ref()), "WFName": text(file_name.ref()), "WFDontIncludeFileExtension": True,
    }, "Named File")
    # Photos and videos go to the Photos app; other files to iCloud Drive/Shortcuts/SyncTa/Inbox.
    # Windows marks media in the queue listing, so this is a "has any value" check, not a type test.
    media = sc.if_has_value(is_media.ref())
    sc.add("savetocameraroll", {"WFInput": token(named.ref())})
    sc.otherwise(media)
    sc.add("documentpicker.save", {
        "WFInput": token(named.ref()),
        "WFFileDestinationPath": text("SyncTa/Inbox/", file_name.ref()),
        "WFSaveFileOverwrite": False, "WFAskWhereToSave": False,
    })
    sc.end_if(media)
    sc.add("appendvariable", {"WFVariableName": "Received", "WFInput": token(named.ref())})
    sc.request(base, auth, ("/queue/", encoded.ref()), "DELETE", output="Deleted")
    sc.end_repeat(loop)
    # Preview what arrived, like AirDrop; its share button saves anywhere else ("Save to Files").
    received = sc.if_has_value(variable("Received"))
    sc.add("previewdocument", {"WFInput": token(variable("Received"))})
    sc.end_if(received)
    sc.notify("Synced with ", pc_name.ref())
    return sc, sc.plist(["MenuBar", "WFWorkflowTypeShowInSearch"])  # Mac: in the menu bar


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for old in OUT.glob("*.shortcut"):  # names may change between versions
        old.unlink()
    for build in (syncta_pair, send_to_pc, send_clipboard, get_from_pc):
        sc, data = build()
        path = OUT / f"{sc.name}.shortcut"
        with open(path, "wb") as f:
            plistlib.dump(data, f, fmt=plistlib.FMT_XML, sort_keys=True)
        print(f"{path.name}: {len(sc.actions)} actions")


if __name__ == "__main__":
    main()
