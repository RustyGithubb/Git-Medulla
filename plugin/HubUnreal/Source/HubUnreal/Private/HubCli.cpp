#include "HubCli.h"

#include "Async/Async.h"
#include "HAL/FileManager.h"
#include "HAL/PlatformMisc.h"
#include "HAL/PlatformProcess.h"
#include "HubText.h"
#include "Misc/FileHelper.h"
#include "Misc/Paths.h"
#include "Policies/CondensedJsonPrintPolicy.h"
#include "Serialization/JsonReader.h"
#include "Serialization/JsonSerializer.h"
#include "Serialization/JsonWriter.h"

namespace
{
	constexpr int32 Schema = 1;

	/** Le Hub écrit l'emplacement de son programme dans son dossier de réglages, à chaque lancement. */
	FString Program()
	{
#if PLATFORM_WINDOWS
		const FString Settings = FPlatformMisc::GetEnvironmentVariable(TEXT("APPDATA")) / TEXT("UE Hub") / TEXT("config");
#else
		FString Config = FPlatformMisc::GetEnvironmentVariable(TEXT("XDG_CONFIG_HOME"));
		if (Config.IsEmpty() || FPaths::IsRelative(Config))
		{
			Config = FPlatformMisc::GetEnvironmentVariable(TEXT("HOME")) / TEXT(".config");
		}
		const FString Settings = Config / TEXT("uehub");
#endif
		FString Path;
		FFileHelper::LoadFileToString(Path, *(Settings / TEXT("hub-cli.txt")));
		Path.TrimStartAndEndInline();
		return !Path.IsEmpty() && !FPaths::IsRelative(Path) && FPaths::FileExists(Path) ? Path : FString();
	}

	FHubAnswer Fail(const FText& Message)
	{
		FHubAnswer Answer;
		Answer.Error = Message.ToString();
		return Answer;
	}

	FHubAnswer Read(const FString& Text)
	{
		TSharedPtr<FJsonObject> Json;
		double Format = 0;
		const bool bRead = FJsonSerializer::Deserialize(TJsonReaderFactory<>::Create(Text), Json) && Json.IsValid();
		if (!bRead || !Json->TryGetNumberField(TEXT("schema"), Format))
		{
			return Fail(HUB_TEXT("Le Hub n'a pas répondu. Ouvre-le, puis recommence.", "The Hub did not answer. Open it, then try again."));
		}
		if (static_cast<int32>(Format) != Schema)
		{
			return Fail(HUB_TEXT("Le Hub et son plugin n'ont pas la même version. Réinstalle le plugin depuis le Hub.", "The Hub and its plugin have different versions. Reinstall the plugin from the Hub."));
		}
		FHubAnswer Answer;
		const TSharedPtr<FJsonObject>* Part = nullptr;
		if (Json->TryGetBoolField(TEXT("ok"), Answer.bOk) && Answer.bOk)
		{
			Answer.bOk = Json->TryGetObjectField(TEXT("data"), Part);
			Answer.Data = Answer.bOk ? *Part : nullptr;
		}
		else if (Json->TryGetObjectField(TEXT("error"), Part))
		{
			(*Part)->TryGetStringField(TEXT("message"), Answer.Error);
			(*Part)->TryGetStringField(TEXT("open"), Answer.Panel);
		}
		return Answer;
	}

	/** Le projet, le message et les fichiers passent par un fichier : aucun guillemet ni accent à protéger. */
	FHubAnswer Ask(const FHubDemand& Demand, const FString& Project)
	{
		const FString Cli = Program();
		if (Cli.IsEmpty())
		{
			return Fail(HUB_TEXT("Hub introuvable. Lance-le une fois, puis recommence.", "Hub not found. Start it once, then try again."));
		}
		FString Text;
		const auto Writer = TJsonWriterFactory<TCHAR, TCondensedJsonPrintPolicy<TCHAR>>::Create(&Text);
		Writer->WriteObjectStart();
		Writer->WriteValue(TEXT("project"), Project);
		Writer->WriteValue(TEXT("message"), Demand.Message);
		Writer->WriteValue(TEXT("files"), Demand.Files);
		Writer->WriteObjectEnd();
		Writer->Close();
		const FString Input = FPaths::CreateTempFilename(FPlatformProcess::UserTempDir(), TEXT("hub"), TEXT(".json"));
		if (!FFileHelper::SaveStringToFile(Text, *Input, FFileHelper::EEncodingOptions::ForceUTF8WithoutBOM))
		{
			return Fail(HUB_TEXT("Impossible d'écrire dans le dossier temporaire. Libère de la place.", "Cannot write to the temporary folder. Free some space."));
		}
		FString Output;
		FString Errors;
		int32 Code = 0;
		const FString Params = FString::Printf(TEXT("%s %s --input \"%s\""), *Demand.Command, *Demand.Options, *Input);
		FPlatformProcess::ExecProcess(*Cli, *Params, &Code, &Output, &Errors);
		IFileManager::Get().Delete(*Input, false, true, true);
		return Read(Output);
	}
}

void HubCli::Run(FHubDemand Demand, TFunction<void(const FHubAnswer&)> Done)
{
	const FString Project = FPaths::ConvertRelativePathToFull(FPaths::GetProjectFilePath());
	// Un fil à part : un envoi peut durer, et ne doit pas prendre la place des tâches du moteur.
	Async(EAsyncExecution::Thread, [Demand = MoveTemp(Demand), Project, Done = MoveTemp(Done)]() mutable
	{
		FHubAnswer Answer = Ask(Demand, Project);
		AsyncTask(ENamedThreads::GameThread, [Answer = MoveTemp(Answer), Done = MoveTemp(Done)] { Done(Answer); });
	});
}
