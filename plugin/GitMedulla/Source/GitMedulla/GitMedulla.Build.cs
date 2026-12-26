using UnrealBuildTool;

public class GitMedulla : ModuleRules
{
	public GitMedulla(ReadOnlyTargetRules Target) : base(Target)
	{
		PCHUsage = PCHUsageMode.UseExplicitOrSharedPCHs;
		PrivateDependencyModuleNames.AddRange(new string[]
		{
			"Core", "CoreUObject", "Engine", "AssetRegistry", "ContentBrowser", "Json", "Slate", "SlateCore", "InputCore", "ToolMenus", "UnrealEd"
		});
	}
}
