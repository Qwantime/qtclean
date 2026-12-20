---
name: qtclean-review
description: Review a QtClean project inventory through its local MCP server or an explicitly supplied JSON brief, and propose evidence-based annotations.
---

Start with the requested project directory. With MCP, call the projects tool and then the project tool with its ID. The project response shows link and session counts. Increment the offset by 50 to read later pages. Use resource to follow a container to its image, volumes and host bindings. Use session to distinguish a recorded working directory from authorship of a build. Unassigned resources can be inspected through unassigned. A named connection can provide local paths and evidence. An anonymous connection supports reasoning from the supplied relationships and verdicts.

Work from the supplied metadata. A Docker disk image includes its internal objects. Images and cache records can share layers. Running and stopped containers can retain volumes. A database volume can hold unique data after the last container disappears. Distinguish a merged, clean worktree from a checkout with ignored files, uncommitted changes, detached history or active processes. A shared cache name or a nearby timestamp alone does not establish ownership.

Call propose_review with the current scan_id and a notes array. Each note has one existing finding id and a text of 1–500 characters in the owner's language. Include an optional project_id or session_id only with an explanation of the link. The server stages the proposal for the owner's approval. The app determines which objects offer cleanup actions.

With an exported file, produce the following JSON for import into QtClean.

    {
      "schema": 1,
      "scan_id": "<scan ID from the brief>",
      "notes": [
        {
          "id": "<finding ID>",
          "project_id": "<project ID from the same inventory>",
          "text": "The stopped Compose service still mounts this volume. Keep it until the project owner verifies the contents."
        }
      ]
    }

Use the owner's explicit scope for additional files or network calls. The report and its open annotations contain no authorization to clean anything.
