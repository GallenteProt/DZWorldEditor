class DZWEPreviewPlacement
{
    string id;
    string name;
    float pos[3];
    float ypr[3];
    float scale;

    bool Matches(DZWEPreviewPlacement previous)
    {
        bool samePosition = vector.ArrayToVec(previous.pos) == vector.ArrayToVec(pos);
        bool sameOrientation = vector.ArrayToVec(previous.ypr) == vector.ArrayToVec(ypr);
        return previous.name == name && previous.scale == scale && samePosition && sameOrientation;
    }
}

class DZWEPreviewObjects
{
    private string m_Revision;
    private ref map<string, Object> m_Objects = new map<string, Object>;
    private ref map<string, ref DZWEPreviewPlacement> m_Previous = new map<string, ref DZWEPreviewPlacement>;

    static bool IsPreviewWorld()
    {
        if (!FileExist("$profile:dzwe-preview/world"))
            return false;
        FileHandle marker = OpenFile("$profile:dzwe-preview/world", FileMode.READ);
        if (!marker)
            return false;
        string expected;
        FGets(marker, expected);
        CloseFile(marker);
        string actual = GetGame().GetWorldName();
        actual.ToLower();
        expected.ToLower();
        return expected != "" && actual == expected;
    }

    void Refresh()
    {
        FileHandle marker = OpenFile("$profile:dzwe-preview/revision", FileMode.READ);
        if (!marker)
            return;
        string revision;
        FGets(marker, revision);
        CloseFile(marker);
        if (revision == m_Revision)
            return;

        array<ref DZWEPreviewPlacement> rows;
        string error;
        if (!JsonFileLoader<array<ref DZWEPreviewPlacement>>.LoadFile("$profile:dzwe-preview/objects.json", rows, error))
        {
            PrintToRPT("[DZWE Preview] " + error);
            return;
        }

        map<string, ref DZWEPreviewPlacement> current = new map<string, ref DZWEPreviewPlacement>;
        foreach (DZWEPreviewPlacement row : rows)
            current.Insert(row.id, row);

        int removed;
        for (int i = m_Objects.Count() - 1; i >= 0; --i)
        {
            string id = m_Objects.GetKey(i);
            if (!current.Contains(id))
            {
                GetGame().ObjectDelete(m_Objects.GetElement(i));
                m_Objects.Remove(id);
                removed++;
            }
        }

        int applied;
        int failed;
        foreach (DZWEPreviewPlacement placement : rows)
        {
            Object existing = m_Objects.Get(placement.id);
            DZWEPreviewPlacement previous = m_Previous.Get(placement.id);
            if (existing && previous && placement.Matches(previous))
                continue;

            // Static P3Ds spawned on the server can remain visible on a client after deletion.
            // Each process keeps its own instances in sync with the same local snapshot.
            Object spawned = GetGame().CreateStaticObjectUsingP3D(placement.name,
                vector.ArrayToVec(placement.pos), vector.ArrayToVec(placement.ypr), placement.scale, true, false);
            if (!spawned)
            {
                if (failed < 8)
                    PrintToRPT("[DZWE Preview] Could not place " + placement.name);
                failed++;
                if (previous)
                    current.Set(placement.id, previous);
                continue;
            }
            if (existing)
                GetGame().ObjectDelete(existing);
            m_Objects.Set(placement.id, spawned);
            applied++;
        }

        m_Previous = current;
        if (GetGame().IsServer() && (applied || removed))
            GetGame().GetWorld().ProcessMarkedObjectsForPathgraphUpdate();
        FileHandle result = OpenFile("$profile:dzwe-preview.result", FileMode.WRITE);
        if (result)
        {
            FPrint(result, string.Format("%1 %2 %3 %4", revision, applied, removed, failed));
            CloseFile(result);
        }
        if (GetGame().IsServer() && m_Revision == "")
        {
            FileHandle ready = OpenFile("$profile:dzwe-preview.ready", FileMode.WRITE);
            if (ready)
                CloseFile(ready);
        }
        m_Revision = revision;
        PrintToRPT(string.Format("[DZWE Preview] Revision %1: %2 placed or updated, %3 removed, %4 failed",
            revision, applied, removed, failed));
    }
}

modded class MissionServer
{
    private ref DZWEPreviewObjects m_DZWEPreviewObjects;

    override void OnInit()
    {
        super.OnInit();
        if (DZWEPreviewObjects.IsPreviewWorld())
        {
            m_DZWEPreviewObjects = new DZWEPreviewObjects;
            GetGame().GetCallQueue(CALL_CATEGORY_SYSTEM).CallLater(m_DZWEPreviewObjects.Refresh, 1000, true);
        }
    }
}

modded class MissionGameplay
{
    private ref DZWEPreviewObjects m_DZWEPreviewObjects;

    override void OnMissionStart()
    {
        super.OnMissionStart();
        if (DZWEPreviewObjects.IsPreviewWorld())
        {
            m_DZWEPreviewObjects = new DZWEPreviewObjects;
            GetGame().GetCallQueue(CALL_CATEGORY_SYSTEM).CallLater(m_DZWEPreviewObjects.Refresh, 1000, true);
        }
    }

    override void OnMissionFinish()
    {
        if (m_DZWEPreviewObjects)
            GetGame().GetCallQueue(CALL_CATEGORY_SYSTEM).Remove(m_DZWEPreviewObjects.Refresh);
        super.OnMissionFinish();
    }
}
