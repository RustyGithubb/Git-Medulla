using UnrealBuildTool;

public class HubUnreal : ModuleRules
{
	public HubUnreal(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = PCHUsageMode.UseExplicitOrSharedPCHs;
		PrivateDependencyModuleNames.AddRange(new string[]
		{
			"Core", "CoreUObject", "Engine", "AssetRegistry", "ContentBrowser", "Json", "Slate", "SlateCore", "InputCore", "ToolMenus", "UnrealEd"
		});
	}
}
