// 从与 lazer 对应的 NuGet 包提取原始嵌入资源，生成只含 Legacy 的托管 DLL。
#:package ppy.osu.Game.Resources@2026.1203.0

using System.Reflection;
using System.Reflection.Metadata;
using System.Reflection.Metadata.Ecma335;
using System.Reflection.PortableExecutable;

const string prefix = "osu.Game.Resources.Skins.Legacy.";
const string name = "osu-resource-legacy";
using var input = new PEReader(File.OpenRead(Path.Combine(AppContext.BaseDirectory, "osu.Game.Resources.dll")));
var original = input.GetMetadataReader();
var metadata = new MetadataBuilder();
var resources = new BlobBuilder();
var version = original.GetAssemblyDefinition().Version;
metadata.AddModule(0, metadata.GetOrAddString(name + ".dll"), metadata.GetOrAddGuid(Guid.NewGuid()), default, default);
metadata.AddAssembly(metadata.GetOrAddString(name), version, default, default, 0, AssemblyHashAlgorithm.None);
metadata.AddTypeDefinition(TypeAttributes.NotPublic, default, metadata.GetOrAddString("<Module>"),
    default, MetadataTokens.FieldDefinitionHandle(1), MetadataTokens.MethodDefinitionHandle(1));

var directory = input.PEHeaders.CorHeader!.ResourcesDirectory;
var data = input.GetSectionData(directory.RelativeVirtualAddress);
var count = 0;
foreach (var handle in original.ManifestResources)
{
    var entry = original.GetManifestResource(handle);
    var path = original.GetString(entry.Name);
    if (!entry.Implementation.IsNil || !path.StartsWith(prefix, StringComparison.Ordinal))
        continue;

    var offset = checked((int)entry.Offset);
    var reader = data.GetReader(offset, directory.Size - offset);
    var length = reader.ReadInt32();
    resources.Align(8);
    metadata.AddManifestResource(entry.Attributes, metadata.GetOrAddString(path), default, (uint)resources.Count);
    resources.WriteInt32(length);
    resources.WriteBytes(reader.ReadBytes(length));
    count++;
}
if (count == 0)
    throw new InvalidDataException("未找到 Skins/Legacy 资源");

var builder = new ManagedPEBuilder(PEHeaderBuilder.CreateLibraryHeader(),
    new MetadataRootBuilder(metadata), new BlobBuilder(), managedResources: resources);
var image = new BlobBuilder();
builder.Serialize(image);
using var output = File.Create(args.Single());
image.WriteContentTo(output);
Console.WriteLine($"osu.Game.Resources {version}，已提取 {count} 项 Legacy 资源");
