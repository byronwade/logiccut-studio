# Production goals and acceptance tests

## First priority

Keep the main workflows small. Start with Scenes, Editing and Live. A beginner can see the available inputs, select a scene, add a layer, reposition it, test a mic, record, check a take and export a file. Changes should be reversible. Live output needs an explicit destination check, a cancellable countdown and a clear stop control. No equipment should be required to open the app or try a graphic.

## Multi-stage capture

Retain support for hundreds of inputs with a design target of thousands of cameras and microphones across multiple machines. Report inventory, simultaneous ingest, monitoring, recording, mixing and program composition separately. A scrolling list of 1,000 inputs is only an inventory test.

* Assign stable IDs and operator names per stage and device. Discover a device without opening a full stream. Track online, stale, missing, standby and in-use states. Preserve the link between each original, proxy and time base.
* Reserve capacity before taking a feed. Budget decode sessions, USB controllers, network links, VRAM, audio clocks and storage bandwidth on each capture host. Use pinned program sources, a warm preview set and demand-driven proxy tiles. Keep unselected inputs out of the render loop.
* For large installations use multiple timestamped capture and isolated recording nodes. Send lower-bandwidth proxies to the director. Route high quality feeds to redundant submixes and recorders. Reconcile gaps against timecode when reconnecting originals. Keep local recording running through a director disconnect.
* Group channels by stage, role, participant and bus. Route audio separately from video. Include listen-only and talkback paths. Measure A/V offset and drift across devices. Keep the test mic outside Program.
* Verify with increasing loads of 6, 32, 100, 256, 1,000 and 2,000 sources. Record hardware, codecs, resolution, actual active source count, node topology, durations, timecode drift, input loss, dropped program frames, memory growth, disk margin and p50/p95/p99 switch times. Exercise reconnects, hot-plugs, slow storage, node loss and rehearsed failover under sustained load.
* A deployment qualifies only at the highest sustained configuration it has actually passed. Save a dated machine-readable report with evidence, failed cases and pass criteria agreed for that production. No universal stream-count guarantee.

## Physical lighting tied to scenes

A scene can include a lighting look with individual levels, color temperatures and fade times. Expose this in scene actions and Plugins. Hide device details from the main canvas. A draft does not move real equipment. Preview the change virtually and require explicit arming for the selected devices. The operator can always hold, disarm, restore a previous look or take manual control.

Use a device adapter with named fixtures, groups, health, calibration and feedback. A scene transition cues an approved look after Program changes. For automatic correction, estimate exposure from a selected image region, report confidence, respect a dead band, bound each adjustment and its rate, and pause on stale readings, failed acknowledgements or manual override. Keep the output and editing interfaces responsive if a fixture disconnects. Never give a model raw device or network commands.

Separate simulation, an acknowledged test adapter and a calibrated physical rig in all acceptance records. Validate every venue with its authorized operator. No unsupervised changes on an unverified rig. Future adapter targets include lighting consoles, networked LED panels and smart-light bridges.
