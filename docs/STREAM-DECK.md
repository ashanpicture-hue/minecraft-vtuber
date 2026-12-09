# Stream Deck & External Hotkey Integration

Trigger expressions, custom recorded poses, 3D held props (like the Coffee Mug or Smartphone), emotes, particles, and lighting presets **without alt-tabbing or stealing focus from fullscreen Minecraft**.

Unlike keyboard-macro hotkeys—which often fail when Minecraft runs in exclusive fullscreen or as Administrator—**Minecraft VTuber Studio** exposes a local HTTP & WebSocket API on `http://localhost:8417`.

---

## Quick Setup for Elgato Stream Deck

1. Open the **Elgato Stream Deck** app.
2. Drag **System → Website** onto any button.
3. Check **"Access in background"** (important so it does not open a browser tab).
4. Paste one of the trigger URLs below into the **URL** field:

| Button Label | URL | What It Does |
|---|---|---|
| **Sip Coffee Emote** | `http://localhost:8417/api/trigger?action=emote&value=coffee_sip` | Equips Coffee Mug, raises hand to sip, happy face |
| **Wave Emote** | `http://localhost:8417/api/trigger?action=emote&value=wave` | Waves right arm with happy expression |
| **Check Phone** | `http://localhost:8417/api/trigger?action=emote&value=phone_check` | Equips Smartphone and looks down at it |
| **Happy Face** | `http://localhost:8417/api/trigger?action=expression&value=happy` | Switches to Happy expression |
| **Sunglasses** | `http://localhost:8417/api/trigger?action=expression&value=sunglasses` | Equips pixel sunglasses |
| **Reset Face** | `http://localhost:8417/api/trigger?action=expression&value=none` | Returns to normal expression |
| **Equip Coffee Mug** | `http://localhost:8417/api/trigger?action=item&value=coffee` | Holds Coffee Mug in right hand |
| **Equip Diamond Sword** | `http://localhost:8417/api/trigger?action=item&value=sword` | Holds Diamond Sword in right hand |
| **Hearts Burst** | `http://localhost:8417/api/trigger?action=particle&value=hearts` | Spawns 3D voxel hearts |
| **Damage Flash** | `http://localhost:8417/api/trigger?action=particle&value=damage` | Red damage flash + particles |
| **Nether Lighting** | `http://localhost:8417/api/trigger?action=preset&value=nether` | Switches scene to Nether lighting |
| **Custom Pose** | `http://localhost:8417/api/trigger?action=pose&value=YOUR_POSE_NAME` | Plays your recorded pose/clip |

> **Tip:** Inside the app's **Emotes & Stream Deck** panel, you can click **Copy Stream Deck URL** for any action or custom pose.

---

## POST API & Touch Portal / Bitfocus Companion / Twitch Bots

You can also send a `POST` request with JSON to `http://localhost:8417/api/trigger`:

```bash
curl -X POST http://localhost:8417/api/trigger \
  -H "Content-Type: application/json" \
  -d '{"action": "emote", "value": "coffee_sip"}'
```

### Health / Status Check

`GET http://localhost:8417/api/status` returns:

```json
{
  "ok": true,
  "overlays": 1,
  "clients": 2
}
```

### Supported Actions

| `action` | `value` examples |
|---|---|
| `emote` | `coffee_sip`, `wave`, `phone_check`, or any custom emote ID/name |
| `pose` | Any saved custom pose name or ID |
| `expression` | `none`, `happy`, `angry`, `surprised`, `sunglasses` |
| `item` | `none`, `coffee`, `phone`, `sword`, `pickaxe`, `mic`, `torch`, `custom` |
| `particle` | `hearts`, `notes`, `redstone`, `damage` |
| `preset` | `studio`, `nether`, `end`, `daylight`, `torchlight` |
