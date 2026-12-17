# Studio scene files, version 1

Studio reads and writes a UTF-8 text file ending in `.scene`. Use **Open** with `sandbox/assets/studio/rotor.scene` for a mixed example. Paths are relative to the launch directory or absolute. Choose **Samples** in the [Studio browser](STUDIO.md#finding-scenes) or enter a path. **System...** and **Folder...** use owned Windows dialogs. All three routes share the document transaction and unsaved-change policy.

## Records

Use LF or CRLF, no byte order mark. The writer uses LF. The first line must be exactly `GamoramaStudio 1`. The second is the title. Next comes one world record followed by the declared number of object records and a line containing only `end`. Separate parameter tokens by ASCII whitespace. A single literal tab separates the final parameter from each object name. Object names may contain spaces. The case of keywords matters.

```text
GamoramaStudio 1
Falling circle
world 240 0 -9.81 8 3 true Maximum Global 16 0 false false false 1 2
object 0 Static box 0 -1 0 2 0.1 1 0 0 0 0.6 0 false false	Floor
object 1 Dynamic circle 0 2 0 0.25 0.25 1 0 0 0 0.6 0.5 false true	Marble
end
```

| Record | Ordered fields after the keyword |
| --- | --- |
| world | Hz, gravity X and Y, velocity passes, position passes, warm start, restitution rule, CCD advancement, CCD advance budget, minimum travel, detailed tracking, parallel angular geometry, parallel velocity islands, worker count, object count |
| object | ID, body kind, shape, X, Y, angle in radians, half X, half Y, mass, velocity X, velocity Y, angular velocity, friction, restitution, sensor, physical CCD, tab then name |

Use decimal integers for counts and IDs, finite binary64 values written in decimal for real quantities and `true` or `false` for flags. Rust's floating-point display and parsing preserve representable values across a round trip. There is no fixed-decimal rounding on save. Names and titles preserve original Unicode without normalization. Names must contain a non-whitespace character, contain no control characters and be at most 256 UTF-8 bytes. The title follows the same rules. File size is at most 4 MiB and a document has 0 to 4,096 objects. IDs are distinct integers from 0 through 4,294,967,294. Names need not be unique.

Supported kinds are `Static`, `Dynamic` and `Kinematic`. Shapes are `box` and `circle`. Both circle half sizes must equal the radius. Only dynamic bodies have a physical mass and optional physical CCD. Use the canonical mass placeholder 1 for other bodies, zero velocity and spin for static bodies. One centered collider follows each body. The engine computes dynamic inertia from geometry and mass. The bare-body fallback is 1. A sensor enables continuous observations. Physical CCD is a separate dynamic-body flag. World mix values are `Maximum`, `Minimum`, `Average` and `Multiply`. CCD modes are `Global` and `CausalGroups`. See the [control and units reference](STUDIO.md) for bounds.

Objects are emitted and instantiated in ascending numeric ID order. No references link objects. Handles, world tokens, caches, solver state, threads, selection, camera, settings for the workspace, inspector buffers and prediction jobs never enter this format. The trace digest uses 64-bit FNV-1a over the canonical encoded document. Tests additionally compare typed values and authoritative bodies. The digest is for comparison, with SHA-256 used separately for archive integrity.

## Loading and saving

Open reads at most the size limit plus one byte. Parsing rejects unknown versions, unexpected record types, missing fields, invalid UTF-8, duplicate IDs, truncated files and trailing data. A candidate physics world validates every definition and the world settings before the active document, mappings, selection, drafts or history change. Valid initial stacks, touching faces and intentional overlaps in files are allowed. A successful load selects the lowest ID, frames the new scene and begins clean history. Failed Open retains the old scene, including when Discard was chosen before the load failed.

Save uses the current path. Save As and the first Save request a path. Manual entry and the selection-only Windows picker both attempt create-only publication. If the destination already exists, including when another writer just created it, Studio shows one Replace confirmation bound to that path. Confirming authorizes replacement at that path. Cancel leaves the file and pending edits intact. Save includes a valid pending object draft. Its candidate world and text are prepared first. The draft becomes one history entry only after file publication. A failed save keeps the document, draft, destination association and history unchanged. Number fields require Enter before leaving the field.

The writer creates an exclusive temporary sibling, writes all bytes, calls `sync_all`, closes the handle, then publishes. For a new file it uses a hard link so a competing creator wins safely. For replacement it uses Rust's same-directory `std::fs::rename`. Windows file sharing or permissions can block replacement. On local filesystems supporting atomic rename, readers opening the name see a whole old or new file. A volume without hard links can reject new saves. Regular files only, final symlinks rejected. The previous destination is never opened for truncation and there is no delete-first fallback. The writer attempts cleanup after failure. A crash can leave a hidden temporary sibling. There is no directory sync, backup policy, file locking, external change detection, preservation of destination-specific permissions or universal power-loss guarantee. Test on the target volume before relying on network or removable storage.

## Migration

The STUDIO-002 document was memory-only. Its two named ramps, marble and boundary layout now form part of the initial scene. All are ordinary definitions. Studio's format is independent of the engine's generic ECS JSON component codecs. Unsupported versions require an explicit future migration.
