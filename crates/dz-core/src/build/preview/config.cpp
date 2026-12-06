class CfgPatches
{
    class DZWEPreviewBridge
    {
        requiredAddons[] = {"DZ_Data"};
        units[] = {};
        weapons[] = {};
    };
};
class CfgMods
{
    class DZWEPreviewBridge
    {
        type = "mod";
        dependencies[] = {"Mission"};
        class defs
        {
            class missionScriptModule
            {
                value = "";
                files[] = {"DZWEPreviewBridge/scripts/5_Mission"};
            };
        };
    };
};
