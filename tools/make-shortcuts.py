"""Generate Syncta's Apple Shortcuts as unsigned .shortcut files (XML property lists).

    python tools/make-shortcuts.py          -> shortcuts/unsigned/*.shortcut

iOS only imports *signed* shortcuts, so sign them on a Mac with shortcuts/sign.sh
(wraps `shortcuts sign --mode anyone`). The structure follows the plist format used by the
Shortcuts app (as encoded by the open-source Cherri compiler): actions reference each other's
output by UUID, and text with variables is a WFTextTokenString whose U+FFFC placeholders are
mapped in attachmentsByRange by UTF-16 offset.

All four shortcuts read their connection settings from iCloud Drive/Shortcuts/Syncta/config.json,
which "Syncta Pair" writes from the PC's pairing QR code (see src/setup.rs: pairing_payload).
"""
import plistlib
import uuid
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "shortcuts" / "unsigned"
CONFIG_PATH = "Syncta/config.json"
OBJ = "￼"  # placeholder character for an inline variable

CLIENT_VERSION = "5114.0.8.3"  # Shortcuts on iOS/macOS 27.2
SLATE = 3031607807              # grey icon colour, matches the Syncta logo
GLYPH = 59511


def new_uuid() -> str:
    return str(uuid.uuid4()).upper()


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


def file_value(ref: dict) -> dict:
    return {"Value": ref, "WFSerializationType": "WFTokenAttachmentParameterState"}


class Shortcut:
    def __init__(self, name: str):
        self.name, self.actions = name, []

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
        }, "Syncta Config File")
        cfg = self.add("detect.dictionary", {"WFInput": token(f.ref())}, "Syncta Config")
        base = self.add("gettext", {
            "WFTextActionText": text("https://", cfg.ref("host"), ":", cfg.ref("port"), "/api/v1"),
        }, "Syncta API")
        auth = self.add("gettext", {"WFTextActionText": text("Bearer ", cfg.ref("token"))}, "Syncta Auth")
        return cfg, base, auth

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

    def plist(self, types: list, inputs: list | None = None, uses_input: bool = False) -> dict:
        return {
            "WFWorkflowActions": self.actions,
            "WFWorkflowClientVersion": CLIENT_VERSION,
            "WFWorkflowMinimumClientVersion": 900,
            "WFWorkflowMinimumClientVersionString": "900",
            "WFWorkflowIcon": {"WFWorkflowIconStartColor": SLATE, "WFWorkflowIconGlyphNumber": GLYPH},
            "WFWorkflowImportQuestions": [],
            "WFWorkflowTypes": types,
            "WFWorkflowInputContentItemClasses": inputs or [],
            "WFWorkflowOutputContentItemClasses": [],
            "WFWorkflowHasShortcutInputVariables": uses_input,
            "WFWorkflowNoInputBehavior": {},
        }


def syncta_pair() -> tuple[Shortcut, dict]:
    sc = Shortcut("Syncta Pair")
    code = sc.add("scanbarcode", {}, "QR Code")
    data = sc.add("detect.dictionary", {"WFInput": token(code.ref())}, "Pairing Data")
    g = sc.if_has_value(data.ref("syncta"))
    sc.add("documentpicker.save", {
        "WFInput": token(code.ref()), "WFFileDestinationPath": text(CONFIG_PATH),
        "WFSaveFileOverwrite": True, "WFAskWhereToSave": False,
    })
    url = sc.add("gettext", {"WFTextActionText": text("http://", data.ref("host"), ":", data.ref("setup"), "/ca.cer")}, "Certificate URL")
    sc.add("openurl", {"WFInput": token(url.ref()), "Show-WFInput": True})
    sc.add("alert", {
        "WFAlertActionTitle": text("Paired with ", data.ref("name")),
        "WFAlertActionMessage": text(
            "Now trust the certificate that just downloaded:\n"
            "1. Settings → General → VPN & Device Management → Syncta Local CA → Install\n"
            "2. Settings → General → About → Certificate Trust Settings → turn on Syncta Local CA\n\n"
            "On a Mac: open the downloaded file and set it to Always Trust in Keychain Access."
        ),
        "WFAlertActionCancelButtonShown": False,
    })
    sc.otherwise(g)
    sc.add("alert", {
        "WFAlertActionTitle": text("Not a Syncta code"),
        "WFAlertActionMessage": text("Run `syncta pair` on your PC and scan the QR code it shows."),
        "WFAlertActionCancelButtonShown": False,
    })
    sc.end_if(g)
    return sc, sc.plist(["WFWorkflowTypeShowInSearch"])


def send_to_pc() -> tuple[Shortcut, dict]:
    sc = Shortcut("Send to PC")
    cfg, base, auth = sc.connection()
    loop = sc.repeat_each(SHORTCUT_INPUT)
    sc.request(base, auth, ("/files",), "POST", {
        "WFHTTPBodyType": "Form",
        "WFFormValues": fields([("file", 5, file_value(variable("Repeat Item")))]),
    })
    sc.end_repeat(loop)
    sc.notify("Sent to ", cfg.ref("name"))
    inputs = ["WFGenericFileContentItem", "WFImageContentItem", "WFPDFContentItem", "WFAVAssetContentItem",
              "WFStringContentItem", "WFURLContentItem", "WFRichTextContentItem"]
    return sc, sc.plist(["ActionExtension", "WFWorkflowTypeShowInSearch"], inputs, uses_input=True)


def send_clipboard() -> tuple[Shortcut, dict]:
    sc = Shortcut("Send Clipboard to PC")
    cfg, base, auth = sc.connection()
    clip = sc.add("getclipboard", {}, "Clipboard")
    g = sc.if_has_value(clip.ref())
    sc.request(base, auth, ("/clipboard",), "POST", {
        "WFHTTPBodyType": "JSON",
        "WFJSONValues": fields([("text", 0, text(clip.ref()))]),
    })
    sc.notify("Clipboard sent to ", cfg.ref("name"))
    sc.end_if(g)
    return sc, sc.plist(["WFWorkflowTypeShowInSearch"])


def get_from_pc() -> tuple[Shortcut, dict]:
    sc = Shortcut("Get from PC")
    cfg, base, auth = sc.connection()
    clip = sc.request(base, auth, ("/clipboard",), output="PC Clipboard")
    g = sc.if_has_value(clip.ref())
    sc.add("setclipboard", {"WFInput": token(clip.ref())})
    sc.end_if(g)
    queue = sc.request(base, auth, ("/queue",), output="Queue")
    loop = sc.repeat_each(queue.ref())
    name = sc.add("urlencode", {"WFInput": text(variable("Repeat Item", "name")), "WFEncodeMode": "Encode"}, "Encoded Name")
    item = sc.request(base, auth, ("/queue/", name.ref()), output="Queued File")
    sc.add("documentpicker.save", {
        "WFInput": token(item.ref()),
        "WFFileDestinationPath": text("Syncta/Inbox/", variable("Repeat Item", "name")),
        "WFSaveFileOverwrite": False, "WFAskWhereToSave": False,
    })
    sc.request(base, auth, ("/queue/", name.ref()), "DELETE", output="Deleted")
    sc.end_repeat(loop)
    sc.notify("Synced with ", cfg.ref("name"))
    return sc, sc.plist(["WFWorkflowTypeShowInSearch"])


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for build in (syncta_pair, send_to_pc, send_clipboard, get_from_pc):
        sc, data = build()
        path = OUT / f"{sc.name}.shortcut"
        with open(path, "wb") as f:
            plistlib.dump(data, f, fmt=plistlib.FMT_XML, sort_keys=True)
        print(f"{path.name}: {len(sc.actions)} actions")


if __name__ == "__main__":
    main()
